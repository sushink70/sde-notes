# Linux Namespaces: A Comprehensive Deep Dive

## I. Foundation: The Philosophical Model

Linux namespaces are the fundamental isolation primitive that makes containerization possible. Think of them as creating **parallel universes** within a single kernel — each namespace provides an isolated view of a global system resource, allowing processes to believe they own the entire resource space while actually sharing the underlying kernel.

**Core Insight:** Namespaces don't virtualize hardware (like VMs). They virtualize the kernel's *view* of resources. This is partition, not emulation.

---

## II. The Seven Namespace Types

### 1. **Mount Namespace (CLONE_NEWNS)** — File System Isolation
*First namespace, introduced in 2002*

**What it isolates:** The filesystem mount table.

**Mental Model:** Each mount namespace has its own tree of mount points. Processes see different filesystem hierarchies.

```c
// Creating a new mount namespace
#define _GNU_SOURCE
#include <sched.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/wait.h>
#include <unistd.h>
#include <sys/mount.h>

static int child_func(void* arg) {
    // This runs in new mount namespace
    printf("Child PID: %ld\n", (long)getpid());
    
    // Mount a tmpfs - only visible in this namespace
    if (mount("tmpfs", "/mnt", "tmpfs", 0, "") == -1) {
        perror("mount");
        return 1;
    }
    
    printf("Mounted tmpfs in child namespace\n");
    system("mount | grep tmpfs");
    
    return 0;
}

int main() {
    const int STACK_SIZE = 1024 * 1024;
    char* stack = malloc(STACK_SIZE);
    char* stack_top = stack + STACK_SIZE;
    
    pid_t pid = clone(child_func, stack_top, 
                      CLONE_NEWNS | SIGCHLD, NULL);
    
    waitpid(pid, NULL, 0);
    
    // Parent doesn't see the tmpfs mount
    system("mount | grep tmpfs");
    
    return 0;
}
```

**Key Concepts:**
- **Mount propagation:** `MS_SHARED`, `MS_PRIVATE`, `MS_SLAVE`, `MS_UNBINDABLE`
- **Pivot_root vs chroot:** `pivot_root` changes the root mount, `chroot` just changes the apparent root
- **Mount propagation trees:** Control how mounts propagate between namespaces

---

### 2. **UTS Namespace (CLONE_NEWUTS)** — Hostname/Domain Isolation
*Unix Time-Sharing*

**What it isolates:** Hostname and NIS domain name.

```c
static int child_func(void* arg) {
    sethostname("container-host", 14);
    
    char hostname[256];
    gethostname(hostname, sizeof(hostname));
    printf("Hostname in child: %s\n", hostname);
    
    return 0;
}

int main() {
    // ... clone with CLONE_NEWUTS
}
```

**Why it matters:** Allows containers to have unique identities without affecting the host system.

---

### 3. **IPC Namespace (CLONE_NEWIPC)** — Inter-Process Communication Isolation

**What it isolates:**
- System V IPC objects (message queues, semaphores, shared memory)
- POSIX message queues

```c
#include <sys/ipc.h>
#include <sys/msg.h>

static int child_func(void* arg) {
    // Create message queue - only visible in this IPC namespace
    key_t key = ftok("/tmp", 'A');
    int msgid = msgget(key, 0666 | IPC_CREAT);
    
    printf("Message queue ID in child: %d\n", msgid);
    
    // Parent won't see this queue
    return 0;
}
```

**Critical detail:** Each IPC namespace has independent `/proc/sys/kernel/` parameters for IPC resources.

---

### 4. **PID Namespace (CLONE_NEWPID)** — Process ID Isolation

**What it isolates:** Process ID number space.

**The Deep Truth:** This is where things get intellectually beautiful.

```c
static int child_func(void* arg) {
    printf("Child PID in its namespace: %ld\n", (long)getpid());
    printf("Child PID in parent namespace: %ld\n", (long)*(pid_t*)arg);
    
    // This process is PID 1 in its namespace!
    // It won't see any processes from parent namespace
    
    system("ps aux");  // Will only show processes in this namespace
    
    return 0;
}

int main() {
    // ... 
    pid_t child_pid = clone(child_func, stack_top,
                           CLONE_NEWPID | SIGCHLD, &child_pid);
}
```

**Crucial insights:**
- The first process in a PID namespace becomes **PID 1** (the init process)
- PID 1 has special responsibilities: reaping orphaned children
- Processes can see their PID in multiple namespaces (nested hierarchy)
- `/proc` filesystem shows the namespace's view

**PID namespace hierarchy:**
```
Root PID namespace
  ├─ PID 1234 (parent view)
  │   └─ Creates child namespace
  │       └─ PID 1 (child view of same process)
  │           └─ Child processes start at PID 2, 3...
```

---

### 5. **Network Namespace (CLONE_NEWNET)** — Network Stack Isolation

**What it isolates:**
- Network devices
- IP addresses
- Routing tables
- Firewall rules (iptables)
- `/proc/net` directory
- Port numbers
- Unix domain sockets

**This is the most complex namespace.**

```c
// Creating isolated network namespace
static int child_func(void* arg) {
    // This namespace starts with ONLY a loopback interface
    system("ip link show");
    
    // Typically you'd use veth pairs to connect namespaces
    return 0;
}
```

**Real-world setup (from shell):**
```bash
# Create network namespace
ip netns add blue_ns

# Create veth pair (virtual ethernet)
ip link add veth0 type veth peer name veth1

# Move one end to namespace
ip link set veth1 netns blue_ns

# Configure in host
ip addr add 10.0.0.1/24 dev veth0
ip link set veth0 up

# Configure in namespace
ip netns exec blue_ns ip addr add 10.0.0.2/24 dev veth1
ip netns exec blue_ns ip link set veth1 up
ip netns exec blue_ns ip link set lo up

# Now they can communicate
ping -c 2 10.0.0.2
```

**Advanced pattern — Network bridges:**
```
Host namespace                Container namespace
    veth0 ←--veth pair--→ veth1
      ↓
   bridge0
      ↓
    eth0 (physical NIC)
```

---

### 6. **User Namespace (CLONE_NEWUSER)** — User/Group ID Isolation

**What it isolates:** User and group IDs.

**Revolutionary capability:** Allows unprivileged processes to gain capabilities within their namespace.

```c
#define _GNU_SOURCE
#include <sched.h>
#include <stdio.h>
#include <sys/types.h>
#include <unistd.h>

static int child_func(void* arg) {
    printf("UID in child: %ld\n", (long)getuid());
    printf("GID in child: %ld\n", (long)getgid());
    
    // Despite being root (UID 0) in this namespace,
    // we're still unprivileged in parent namespace
    
    return 0;
}
```

**UID/GID mapping:**
```c
// Write to /proc/[pid]/uid_map
// Format: <start-in-ns> <start-in-parent> <count>
// Example: "0 1000 1" maps UID 0 in namespace to UID 1000 in parent
```

**Security model:**
- User namespace is the foundation for unprivileged containers
- Each user namespace can create its own subordinate namespaces
- Capabilities are namespace-scoped

---

### 7. **Cgroup Namespace (CLONE_NEWCGROUP)** — Control Group Isolation
*Added in Linux 4.6*

**What it isolates:** The view of `/proc/self/cgroup` and cgroup mounts.

**Purpose:** Prevents processes from seeing their position in the cgroup hierarchy, improving container isolation.

```c
static int child_func(void* arg) {
    // Process sees a virtualized cgroup view
    system("cat /proc/self/cgroup");
    return 0;
}
```

---

## III. Namespace Lifecycle & Management

### Creating Namespaces

**Three system calls:**

1. **`clone()`** — Create process in new namespace
```c
pid_t clone(int (*fn)(void *), void *stack, int flags, void *arg);
// flags: CLONE_NEWNS, CLONE_NEWPID, CLONE_NEWNET, etc.
```

2. **`unshare()`** — Move current process to new namespace
```c
int unshare(int flags);

// Example: Create new mount namespace for current process
unshare(CLONE_NEWNS);
```

3. **`setns()`** — Join existing namespace
```c
int setns(int fd, int nstype);

// Example:
int fd = open("/proc/1234/ns/net", O_RDONLY);
setns(fd, CLONE_NEWNET);  // Join network namespace of PID 1234
```

### The `/proc/[pid]/ns/` Interface

Each process has namespace file descriptors:
```bash
ls -l /proc/$$/ns/
lrwxrwxrwx 1 user user 0 cgroup -> cgroup:[4026531835]
lrwxrwxrwx 1 user user 0 ipc -> ipc:[4026531839]
lrwxrwxrwx 1 user user 0 mnt -> mnt:[4026531840]
lrwxrwxrwx 1 user user 0 net -> net:[4026531992]
lrwxrwxrwx 1 user user 0 pid -> pid:[4026531836]
lrwxrwxrwx 1 user user 0 user -> user:[4026531837]
lrwxrwxrwx 1 user user 0 uts -> uts:[4026531838]
```

**The number in brackets is the inode number** — it uniquely identifies the namespace. Processes in the same namespace share the same inode.

---

## IV. Advanced Patterns & Architecture

### Pattern 1: Nested PID Namespaces

```
Root PID NS (host)
  └─ PID 1000
      └─ creates PID NS A
          └─ PID 1 (appears as 1001 in root)
              └─ creates PID NS B
                  └─ PID 1 (appears as 1002 in root, invisible in NS A)
```

**Rule:** Parent namespaces can see child namespace PIDs, but not vice versa.

### Pattern 2: Network Namespace with Port Forwarding

```c
// Rust example for clarity
use nix::sched::{clone, CloneFlags};
use nix::sys::wait::waitpid;
use std::process::Command;

fn container_child() -> isize {
    // Setup network in namespace
    Command::new("ip")
        .args(&["link", "set", "lo", "up"])
        .status()
        .expect("Failed to bring up lo");
    
    // Bind to port 80 (won't conflict with host)
    // ... your server code
    
    0
}

fn main() {
    const STACK_SIZE: usize = 1024 * 1024;
    let mut stack = vec![0u8; STACK_SIZE];
    
    let flags = CloneFlags::CLONE_NEWNET | CloneFlags::CLONE_NEWPID;
    
    let pid = clone(
        Box::new(container_child),
        &mut stack,
        flags,
        Some(nix::sys::signal::Signal::SIGCHLD as i32)
    ).expect("clone failed");
    
    waitpid(pid, None).expect("waitpid failed");
}
```

### Pattern 3: Capabilities in User Namespaces

```c
// Go example for practical use
package main

import (
    "fmt"
    "os"
    "os/exec"
    "syscall"
)

func main() {
    cmd := exec.Command("/bin/bash")
    
    cmd.SysProcAttr = &syscall.SysProcAttr{
        Cloneflags: syscall.CLONE_NEWUSER | syscall.CLONE_NEWNS,
        UidMappings: []syscall.SysProcIDMap{
            {ContainerID: 0, HostID: os.Getuid(), Size: 1},
        },
        GidMappings: []syscall.SysProcIDMap{
            {ContainerID: 0, HostID: os.Getgid(), Size: 1},
        },
    }
    
    cmd.Stdin = os.Stdin
    cmd.Stdout = os.Stdout
    cmd.Stderr = os.Stderr
    
    if err := cmd.Run(); err != nil {
        fmt.Fprintf(os.Stderr, "Error: %v\n", err)
        os.Exit(1)
    }
}
```

---

## V. Critical Implementation Details

### 1. **Namespace Persistence**
Namespaces exist as long as:
- At least one process is a member, OR
- A file descriptor to `/proc/[pid]/ns/*` is open, OR
- The namespace is bind-mounted

```bash
# Persist a namespace
touch /var/run/netns/myns
mount --bind /proc/$$/ns/net /var/run/netns/myns
```

### 2. **Mount Propagation (Deep Dive)**

```c
// Mark mount as private (default in new mount namespace)
mount(NULL, "/", NULL, MS_PRIVATE | MS_REC, NULL);

// Make mount shared (propagates to other namespaces)
mount(NULL, "/mnt", NULL, MS_SHARED, NULL);

// Slave propagation (receives but doesn't send)
mount(NULL, "/mnt", NULL, MS_SLAVE, NULL);
```

**Propagation tree:**
```
Shared group A
  ├─ Mount in NS1 → propagates to NS2
  └─ Mount in NS2 → propagates to NS1

Slave relationship
  Master NS → propagates to → Slave NS
  Slave NS → does NOT propagate to → Master NS
```

### 3. **PID Namespace Init Process Responsibilities**

```c
#include <signal.h>
#include <sys/wait.h>

void sigchld_handler(int sig) {
    // PID 1 MUST reap zombie children
    while (waitpid(-1, NULL, WNOHANG) > 0);
}

int init_process() {
    signal(SIGCHLD, sigchld_handler);
    
    // PID 1 in namespace - special responsibilities:
    // 1. Reap orphaned processes
    // 2. Handle signals properly
    // 3. Cannot be killed by normal means
    
    // Your container initialization...
    
    return 0;
}
```

### 4. **User Namespace Security Model**

**Key insight:** Capabilities are per-namespace, not global.

```c
// Inside user namespace where you're UID 0:
// You have CAP_NET_ADMIN in THIS namespace
// But NOT in parent namespace

// This works:
system("ip link add dummy0 type dummy");  // Modifies namespace

// This fails (no permission in parent):
system("ip link add dummy0 type dummy");  // If trying to affect parent
```

---

## VI. Performance & Resource Considerations

### Namespace Creation Cost

**Measurements (approximate):**
- **Mount NS:** ~50μs
- **UTS/IPC NS:** ~20μs each
- **PID NS:** ~100μs (more complex due to process hierarchy)
- **Network NS:** ~2-5ms (most expensive — full network stack initialization)
- **User NS:** ~150μs

**Optimization:** Network namespaces are the bottleneck. Container runtimes often create them lazily or pool them.

### Memory Overhead

Each namespace type adds metadata:
- **Network NS:** ~1-2 MB (routing tables, netfilter, etc.)
- **PID NS:** ~few KB (process table metadata)
- **Mount NS:** Variable (depends on mount propagation complexity)

---

## VII. Real-World Container Architecture

**How Docker/Podman uses namespaces:**

```
Container Process
  ├─ PID namespace (isolated process tree)
  ├─ Mount namespace (isolated filesystem)
  │   └─ Pivot root to container rootfs
  ├─ Network namespace (veth pair to bridge)
  ├─ IPC namespace (isolated message queues)
  ├─ UTS namespace (container hostname)
  ├─ User namespace (optional, for rootless)
  └─ Cgroup namespace (virtualized cgroup view)
```

**Combined with:**
- **Cgroups:** Resource limits (CPU, memory, I/O)
- **Capabilities:** Fine-grained privilege control
- **Seccomp:** System call filtering
- **AppArmor/SELinux:** Mandatory access control

---

## VIII. Debugging & Introspection Tools

### Essential Commands

```bash
# List namespaces
lsns

# Execute in namespace
nsenter --target <PID> --mount --uts --ipc --net --pid

# Enter specific namespace type
nsenter --net=/var/run/netns/myns /bin/bash

# View namespace of process
ls -l /proc/<PID>/ns/

# See which processes share namespace
lsns -t net  # Show all network namespaces and their processes
```

### Rust Introspection Example

```rust
use std::fs;
use std::os::unix::fs::MetadataExt;

fn get_namespace_inode(pid: u32, ns_type: &str) -> std::io::Result<u64> {
    let path = format!("/proc/{}/ns/{}", pid, ns_type);
    let metadata = fs::metadata(path)?;
    Ok(metadata.ino())
}

fn in_same_namespace(pid1: u32, pid2: u32, ns_type: &str) -> bool {
    match (get_namespace_inode(pid1, ns_type), 
           get_namespace_inode(pid2, ns_type)) {
        (Ok(ino1), Ok(ino2)) => ino1 == ino2,
        _ => false,
    }
}

fn main() {
    if in_same_namespace(std::process::id(), 1, "net") {
        println!("Same network namespace as init");
    } else {
        println!("Different network namespace");
    }
}
```

---

## IX. Common Pitfalls & Solutions

### Pitfall 1: PID Namespace Without Proper Init

**Problem:** Orphaned processes become zombies.

**Solution:**
```c
// Proper PID 1 implementation
void reap_zombies() {
    while (1) {
        pid_t pid = waitpid(-1, NULL, WNOHANG);
        if (pid <= 0) break;
    }
}

signal(SIGCHLD, reap_zombies);
```

### Pitfall 2: Mount Propagation Confusion

**Problem:** Mounts leaking between namespaces.

**Solution:**
```c
// Always make mount private first
mount(NULL, "/", NULL, MS_REC | MS_PRIVATE, NULL);
```

### Pitfall 3: Network Namespace Without Loopback

**Problem:** `localhost` doesn't work.

**Solution:**
```bash
ip netns exec myns ip link set lo up
```

### Pitfall 4: User Namespace UID Mapping

**Problem:** Permission denied errors.

**Solution:**
```bash
# Proper UID mapping
echo "0 $(id -u) 1" > /proc/$$/uid_map
echo "0 $(id -g) 1" > /proc/$$/gid_map
```

---

## X. Advanced Topics

### 1. Namespace Nesting Limits

- **PID namespaces:** 32 levels max
- **User namespaces:** 32 levels max
- Other namespaces: Generally unlimited nesting

### 2. Namespace Ownership

Each namespace (except user NS) is owned by a user namespace. This determines privilege relationships.

### 3. Time Namespace (Linux 5.6+)

```c
// Virtualize CLOCK_MONOTONIC and CLOCK_BOOTTIME
#include <linux/time_ns.h>

// Allows containers to have different time offsets
clone(child_func, stack_top, CLONE_NEWTIME, NULL);
```

---

## XI. Mental Models for Mastery

### Model 1: Namespace as Lens
Think of namespaces as different "lenses" through which a process views system resources. The kernel maintains one ground truth, but provides filtered views.

### Model 2: Capability Scoping
Capabilities grant powers within namespace boundaries. Root in a user namespace is powerful within its universe, powerless outside.

### Model 3: Hierarchical Visibility
Parent namespaces can see into children (PID, user), but children cannot see parents. This maintains security while allowing management.

---

## XII. Integration Example: Minimal Container in Rust

```rust
use nix::mount::{mount, MsFlags};
use nix::sched::{clone, CloneFlags};
use nix::sys::wait::waitpid;
use nix::unistd::{chdir, chroot, execv, pivot_root, Pid};
use std::ffi::CString;
use std::fs;

const STACK_SIZE: usize = 1024 * 1024;

fn container_main() -> isize {
    // Mount proc filesystem
    mount(
        Some("proc"),
        "/proc",
        Some("proc"),
        MsFlags::empty(),
        None::<&str>,
    ).expect("Failed to mount proc");
    
    // Set hostname
    nix::unistd::sethostname("container").expect("Failed to set hostname");
    
    // Execute shell
    let shell = CString::new("/bin/sh").unwrap();
    execv(&shell, &[shell.clone()]).expect("execv failed");
    
    0
}

fn main() {
    let mut stack = vec![0u8; STACK_SIZE];
    
    // Create all namespaces
    let flags = CloneFlags::CLONE_NEWNS   // Mount
              | CloneFlags::CLONE_NEWUTS  // Hostname
              | CloneFlags::CLONE_NEWIPC  // IPC
              | CloneFlags::CLONE_NEWPID  // PID
              | CloneFlags::CLONE_NEWNET  // Network
              | CloneFlags::CLONE_NEWUSER;// User
    
    let pid = clone(
        Box::new(container_main),
        &mut stack,
        flags,
        Some(nix::sys::signal::Signal::SIGCHLD as i32),
    ).expect("Clone failed");
    
    println!("Container started with PID: {}", pid);
    
    waitpid(pid, None).expect("Wait failed");
}
```

---

## XIII. Conclusion: The Path Forward

You now understand the **seven fundamental isolation mechanisms** that power modern containerization:

1. **Mount** — Filesystem isolation
2. **UTS** — Identity isolation  
3. **IPC** — Communication isolation
4. **PID** — Process isolation
5. **Network** — Network stack isolation
6. **User** — Permission isolation
7. **Cgroup** — Resource view isolation

**Next steps for world-class mastery:**
1. Implement a minimal container runtime from scratch
2. Study the source code of `runc` (Go) or `crun` (C)
3. Experiment with namespace nesting edge cases
4. Profile namespace creation performance
5. Build a network namespace orchestrator

Namespaces are elegant in their simplicity but profound in their implications. They prove that isolation doesn't require hardware virtualization — just carefully scoped views of shared resources.

**Master this, and you've mastered the foundation of cloud-native infrastructure.**

# **What is a Namespace in the Linux Kernel?**

A **Linux namespace is a kernel mechanism that isolates and virtualizes global system resources so that different groups of processes can have their own independent view of the system.**

In simple terms:

Imagine you have one Linux machine running 10 applications.

Normally, processes share the same underlying operating system resources:

- Process IDs (PIDs)
- Network interfaces and routing tables
- Hostname
- Mount points and filesystems
- Inter-process communication (IPC)
- User and group IDs

Now imagine you want each application to behave as if it has its own isolated Linux environment.

For example:

- Application A sees PID 1 as its first process.
- Application B also sees PID 1 as its first process.
- Application A has its own network interfaces.
- Application B has a completely different network configuration.
- Application A sees its own hostname.
- Application B sees a different hostname.

Both applications are running on the **same Linux kernel**, but they see different versions of certain system resources.

This is exactly what Linux namespaces provide.

[Understanding Linux Namespaces: Enhancing Process Isolation and Resource Management](https://images.openai.com/static-rsc-4/XcyWGXW_pGUwahB_pe_rqDxtRtHbdNMHOX7a5TKuQ01VbVDos8O-pnlam2jGcabYYPgzhQQnfXMl6SY8zPPj3eAxemSVo3EWC3cmCkVHwrHipvb7O77QHawXTT0qF8_7QB8hVOzHBMAaeHb2FapMyc_f5RycOLeXofgr45OcFK0?purpose=inline)

[linkedin.com](https://www.linkedin.com/pulse/understanding-linux-namespaces-enhancing-process-hazeq-daneshvar-0eode?utm_source=chatgpt.com)

## **1. First, understand the problem namespaces solve**

Consider a normal Linux system without namespace isolation.

```
                  Linux Operating System
                  ======================

                     Linux Kernel
                          |
          +---------------+----------------+
          |               |                |
      Process A        Process B        Process C
          |               |                |
       PID 101           PID 102          PID 103
          |               |                |
          +---------------+----------------+
                          |
                   Shared Resources
                          |
             +------------+------------+
             |            |            |
           Network      Filesystem     Hostname
             |            |            |
             +------------+------------+
```

All processes operate within the same system-wide resource environment.

For example, if a process changes the system hostname, that change can affect other processes that share the hostname environment.

Similarly, processes generally share the host network namespace, mount namespace, and other global resource views.

**Problem:** How can we run multiple isolated environments on one Linux machine without running separate kernels?

Linux namespaces solve this problem.

## **2. How namespaces change the architecture**

With namespaces, the kernel maintains different resource views for different groups of processes.

```
                       Linux Machine
                    ===================

                       Linux Kernel
                            |
             +--------------+--------------+
             |                             |
        Namespace A                   Namespace B
             |                             |
      +------+-------+              +------+-------+
      |      |       |              |      |       |
    PID NS  NET NS  MNT NS         PID NS  NET NS  MNT NS
      |      |       |              |      |       |
   Process  Process Process       Process  Process Process
      A1      A2     A3             B1      B2     B3
      |                             |
      +-----------------------------+
                    |
             Shared Kernel
                    |
             Physical Hardware
```

Notice something important:

**Namespaces do not create separate kernels. They create isolated views of resources managed by the same kernel.**

This is one of the fundamental concepts behind Linux containers.

## **3. Types of Linux namespaces**

Linux provides eight major namespace types.

| Namespace | Constant          | What it isolates                                           |
| --------- | ----------------- | ---------------------------------------------------------- |
| Mount     | `CLONE_NEWNS`     | Mount points and filesystem mount views                    |
| UTS       | `CLONE_NEWUTS`    | Hostname and domain name                                   |
| IPC       | `CLONE_NEWIPC`    | Inter-process communication resources                      |
| PID       | `CLONE_NEWPID`    | Process IDs                                                |
| Network   | `CLONE_NEWNET`    | Network interfaces, routes, firewall-related network state |
| User      | `CLONE_NEWUSER`   | User and group ID mappings and associated capabilities     |
| Cgroup    | `CLONE_NEWCGROUP` | Cgroup filesystem root view                                |
| Time      | `CLONE_NEWTIME`   | Certain system clocks and their offsets                    |

Let's understand each one.

## **4. PID Namespace**

Very important

A PID namespace isolates process ID numbers.

Normally, every process has a PID assigned by the Linux kernel.

For example:

```
ps aux
```

Output:

```
PID    COMMAND
1      systemd
101    nginx
102    python
103    postgres
```

Now imagine creating a new PID namespace.

Processes inside this namespace see their own PID numbering.

```
                  Linux Kernel
                       |
              +--------+--------+
              |                 |
           Host PID NS       Container PID NS
              |                 |
          systemd (1)        init (1)
          nginx (101)        nginx (2)
          python (102)       python (3)
          postgres (103)     postgres (4)
```

Notice:

The same process can have different PID values depending on which PID namespace is observing it.

For example:

```
Host PID:       2500
Container PID:  1
```

The process is PID 2500 from the host's perspective but PID 1 inside its container.

### **Important: PID 1**

Every PID namespace has its own PID 1.

The first process created in a new PID namespace becomes PID 1.

This process has special responsibilities:

1. It acts as the init process for that PID namespace.
2. It adopts orphaned child processes within the namespace.
3. It has special signal-handling behavior.
4. Its termination causes the kernel to terminate the remaining processes in that PID namespace.

### **Experiment**

You can experiment using `unshare`:

```
sudo unshare --pid --fork --mount-proc bash
```

Inside the new namespace:

```
echo $$
ps aux
```

You should see a different PID environment.

## **5. Network Namespace**

A network namespace isolates networking resources.

Without network namespaces, processes normally share the host's network environment.

With network namespaces, different environments can have independent:

- Network interfaces
- IP addresses
- Routing tables
- Network sockets
- Port number spaces
- Network protocol stacks
- Firewall rules and related network configuration

Architecture:

```
                   Linux Kernel
                        |
             +----------+----------+
             |                     |
         Host NET NS            Container NET NS
             |                     |
        eth0: 192.168.1.10      eth0: 10.0.0.2
        lo                     lo
        Routes                 Routes
        Firewall               Firewall
        Sockets                Sockets
```

For example:

Container A:

```
IP: 10.0.0.2
Port: 8080
```

Container B:

```
IP: 10.0.0.3
Port: 8080
```

Both can listen on port 8080 because they have separate network namespaces.

### **Practical experiment**

Create two network namespaces:

```
sudo ip netns add ns1
sudo ip netns add ns2
```

List them:

```
ip netns list
```

Inspect the network interfaces inside `ns1`:

```
sudo ip netns exec ns1 ip addr
```

Inspect the interfaces inside `ns2`:

```
sudo ip netns exec ns2 ip addr
```

They have independent network environments.

## **6. Mount Namespace**

A mount namespace isolates the mount-point hierarchy seen by processes.

This is especially important for containers.

Imagine your host filesystem:

```
/
├── bin
├── etc
├── home
├── usr
├── var
└── tmp
```

A process in a separate mount namespace can see a different filesystem hierarchy.

For example:

```
Host Mount Namespace

/
├── etc
├── home
├── usr
└── var


Container Mount Namespace

/
├── etc
├── app
├── bin
├── lib
└── tmp
```

The container can have its own root filesystem without requiring another kernel.

### **Experiment**

```
sudo unshare --mount bash
```

Inspect mount information:

```
findmnt
```

You can create mounts in the new namespace without necessarily changing the host's mount view.

**Important:** Mount namespace propagation matters. Shared mount propagation can cause mount events to propagate between namespaces. Private mount propagation prevents that behavior.

## **7. UTS Namespace**

UTS stands for Unix Timesharing System.

A UTS namespace isolates:

- Hostname
- NIS domain name

For example:

Host:

```
hostname
```

Output:

```
linux-host
```

Container:

```
hostname
```

Output:

```
container-01
```

Both processes run on the same physical machine and kernel.

### **Experiment**

```
sudo unshare --uts bash
```

Inside:

```
hostname container-01
hostname
```

Exit the shell and check the host hostname.

The host's hostname should remain unchanged.

## **8. IPC Namespace**

IPC means Inter-Process Communication.

Linux provides several IPC mechanisms:

- System V shared memory
- System V message queues
- System V semaphore arrays
- POSIX message queues

An IPC namespace isolates relevant IPC resources.

For example:

```
                  Linux Kernel
                       |
              +--------+--------+
              |                 |
           IPC NS A           IPC NS B
              |                 |
        Shared Memory A    Shared Memory B
        Message Queue A    Message Queue B
        Semaphores A       Semaphores B
```

Processes in different IPC namespaces cannot normally access each other's namespace-specific System V IPC objects.

This prevents unrelated containers from accidentally sharing IPC resources.

## **9. User Namespace**

Important for container security

A user namespace isolates user and group ID mappings.

This is particularly interesting because it allows a process to have different user identities inside and outside its namespace.

Example:

```
Host:

UID 1000 = normaluser

Container:

UID 0 = root
```

A process can appear as root inside its user namespace while mapping to an unprivileged user on the host.

For example:

```
Container UID 0  --------> Host UID 100000
Container UID 1  --------> Host UID 100001
Container UID 2  --------> Host UID 100002
```

This is called UID mapping.

### **Why is this useful?**

Suppose a process inside a container gets compromised.

If it runs as root in a properly configured user namespace, that does not automatically make it root on the host.

User namespaces also provide namespace-scoped capabilities.

However, user namespaces are not a complete security boundary by themselves. Kernel vulnerabilities and unsafe configuration can still compromise isolation.

## **10. Cgroup Namespace**

A cgroup namespace isolates the view of the cgroup hierarchy.

Cgroups (control groups) are used to organize processes and control or account for resources.

Examples:

- CPU usage
- Memory usage
- I/O usage
- Process limits

Imagine:

```
Host Cgroup Hierarchy:

/
├── system.slice
├── user.slice
└── docker
    ├── container-A
    └── container-B
```

A process inside a cgroup namespace can see its own cgroup hierarchy relative to a namespace-specific root.

Important distinction:

**Cgroup namespaces do not themselves enforce CPU or memory limits.**

The cgroup subsystem and its controllers enforce resource limits.

## **11. Time Namespace**

Time namespaces isolate certain clock views.

Linux supports offsets for:

- `CLOCK_MONOTONIC`
- `CLOCK_BOOTTIME`

This means processes in different time namespaces can observe different values for these clocks.

This is useful for testing applications that depend on system time progression or container environments that need different time offsets.

It does not provide an independent wall-clock time such as a separate `CLOCK_REALTIME`.

# **12. How does the Linux kernel implement namespaces?**

Now let's move from the conceptual level to the kernel implementation.

This is where you should start thinking like a kernel developer.

The important question is:

**How does the kernel know which namespace belongs to a particular process?**

The answer involves kernel structures.

The most important structures are:

1. `task_struct`
2. `nsproxy`
3. Namespace-specific structures

## **12.1 task_struct**

Every Linux process or thread is represented by a kernel structure called `task_struct`.

Simplified representation:

```
struct task_struct {
    pid_t pid;

    struct nsproxy *nsproxy;

    /* Other process information */
};
```

This is a conceptual simplification, not the complete kernel definition.

The `task_struct` contains a pointer to the namespace proxy associated with the task.

## **12.2 nsproxy**

The `nsproxy` structure groups references to several namespace objects.

A simplified representation:

```
struct nsproxy {
    struct mnt_namespace *mnt_ns;

    struct uts_namespace *uts_ns;

    struct ipc_namespace *ipc_ns;

    struct pid_namespace *pid_ns_for_children;

    struct net *net_ns;

    struct time_namespace *time_ns;

    struct time_namespace *time_ns_for_children;

    struct cgroup_namespace *cgroup_ns;
};
```

The actual Linux kernel definition can change between kernel versions.

Notice that the namespace proxy does not contain every namespace type directly. User namespaces, for example, are associated through credentials.

## **12.3 User credentials**

Linux uses the `cred` structure to represent process credentials.

Simplified:

```
struct cred {
    kuid_t uid;
    kgid_t gid;

    struct user_namespace *user_ns;

    /* Capabilities and other credentials */
};
```

The user namespace is associated with the task's credentials rather than simply being another `nsproxy` field.

## **12.4 Overall architecture**

```
                   Linux Kernel
                        |
                        |
                   task_struct
                        |
             +----------+----------+
             |                     |
          nsproxy                 cred
             |                     |
       +-----+------+              |
       |     |      |              |
     mnt   uts     ipc          user_ns
      |     |      |
      |     |      |
     net   pid   cgroup
      |
    time
```

This is a conceptual relationship diagram; actual kernel structures and references have additional details.

# **13. How are namespaces created?**

Linux provides system calls for namespace creation and manipulation.

The important ones are:

| System call | Purpose                                              |
| ----------- | ---------------------------------------------------- |
| `clone()`   | Create a child process with selected namespace flags |
| `unshare()` | Move the calling process into new namespaces         |
| `setns()`   | Join an existing namespace                           |

### **13.1 clone()**

The `clone()` system call creates a child task.

You can specify namespace flags.

Example:

```
clone(
    child_function,
    stack_top,
    CLONE_NEWPID | CLONE_NEWUTS | SIGCHLD,
    NULL
);
```

This creates a child process in new PID and UTS namespaces.

The real function has additional details, including stack and argument handling.

### **13.2 unshare()**

`unshare()` allows the calling process to separate itself from existing namespaces by creating new ones.

Example:

```
unshare(CLONE_NEWUTS);
```

After successfully creating the new UTS namespace, you can change the hostname independently.

### **13.3 setns()**

`setns()` allows a process to join an existing namespace.

Example:

```
int fd = open("/proc/1234/ns/net", O_RDONLY);

setns(fd, CLONE_NEWNET);
```

This joins the network namespace associated with process 1234, subject to the required permissions.

# **14. How Docker uses Linux namespaces**

Now connect the kernel concepts to real-world container technology.

When you execute:

```
docker run -it ubuntu bash
```

Docker creates an isolated environment using multiple Linux kernel features.

Conceptually:

```
                  Physical Linux Host
                          |
                     Linux Kernel
                          |
              +-----------+-----------+
              |                       |
           Host OS                 Container
                                      |
                           +----------+----------+
                           |          |          |
                         PID NS     NET NS     MNT NS
                           |          |          |
                         UTS NS     IPC NS     USER NS
                           |          |          |
                           +----------+----------+
                                      |
                                 Ubuntu Bash
                                      |
                                Application
```

The container receives:

- An isolated process ID view.
- Its own network environment.
- Its own mount hierarchy.
- Its own hostname.
- Isolated IPC resources.
- Potentially its own user ID mappings.
- Its own cgroup view.

Docker also uses other kernel features:

| Feature            | Responsibility               |
| ------------------ | ---------------------------- |
| Namespaces         | Isolation                    |
| Cgroups            | Resource control             |
| Capabilities       | Fine-grained privileges      |
| Seccomp            | System call filtering        |
| AppArmor / SELinux | Mandatory access control     |
| OverlayFS          | Layered container filesystem |

**Remember this distinction:**

- Namespaces answer: What can this process see?
- Cgroups answer: How much resource can this process use?
- Capabilities answer: What privileged operations can this process perform?
- Seccomp answers: Which system calls can this process make?

# **15. Practical experiments**

You can perform these experiments on an Ubuntu Linux machine.

Check your kernel version:

```
uname -r
```

List namespace types:

```
lsns
```

Inspect your current process namespaces:

```
ls -l /proc/self/ns/
```

Example output:

```
cgroup -> cgroup:[4026531835]
ipc    -> ipc:[4026531839]
mnt    -> mnt:[4026531841]
net    -> net:[4026531992]
pid    -> pid:[4026531836]
user   -> user:[4026531837]
uts    -> uts:[4026531838]
```

The numbers in brackets are namespace inode numbers, useful for identifying and comparing namespace instances.

Compare the namespaces of two processes:

```
ls -l /proc/1/ns/
ls -l /proc/self/ns/
```

If two processes have the same namespace inode for a given namespace type, they refer to the same namespace instance.

Try creating a UTS namespace:

```
sudo unshare --uts bash
```

Inside:

```
hostname isolated-container
```

Check:

```
hostname
```

Exit:

```
exit
```

Then check the original hostname again.

# **16. Important kernel source files to study**

If you want to understand namespaces at the kernel implementation level, explore the Linux source tree.

| File / directory                 | What to investigate              |
| -------------------------------- | -------------------------------- |
| `include/linux/nsproxy.h`        | Namespace proxy structure        |
| `include/linux/sched.h`          | `task_struct`                    |
| `include/linux/user_namespace.h` | User namespace definitions       |
| `include/linux/pid_namespace.h`  | PID namespace definitions        |
| `include/linux/mnt_namespace.h`  | Mount namespace definitions      |
| `include/linux/net_namespace.h`  | Network namespace definitions    |
| `kernel/nsproxy.c`               | Namespace proxy management       |
| `kernel/fork.c`                  | Process creation and cloning     |
| `kernel/pid_namespace.c`         | PID namespace implementation     |
| `kernel/user_namespace.c`        | User namespace implementation    |
| `kernel/utsname.c`               | UTS namespace implementation     |
| `kernel/time/namespace.c`        | Time namespace implementation    |
| `fs/namespace.c`                 | Mount namespace implementation   |
| `net/core/net_namespace.c`       | Network namespace implementation |

You can explore the source code here:

- [Linux kernel source code](https://github.com/torvalds/linux?utm_source=chatgpt.com)
- [namespaces(7) Linux manual](https://man7.org/linux/man-pages/man7/namespaces.7.html?utm_source=chatgpt.com)
- [clone(2) Linux manual](https://man7.org/linux/man-pages/man2/clone.2.html?utm_source=chatgpt.com)
- [unshare(2) Linux manual](https://man7.org/linux/man-pages/man2/unshare.2.html?utm_source=chatgpt.com)
- [setns(2) Linux manual](https://man7.org/linux/man-pages/man2/setns.2.html?utm_source=chatgpt.com)

# **17. The mental model you should remember**

When studying namespaces, think about three layers:

**Layer 1: Physical machine**

One physical machine with one running Linux kernel.

**Layer 2: Kernel resource management**

The kernel manages processes, networking, filesystems, memory, credentials and other resources.

**Layer 3: Namespace-based views**

Different groups of processes see different isolated views of selected resources.

The most important insight:

**A namespace does not necessarily duplicate the underlying resource. It changes how a process sees and interacts with that resource.**

For example, a process in a PID namespace sees a different PID hierarchy, but the kernel is still managing the underlying tasks.

## **18. What you should study next**

To develop a deep understanding of Linux kernel namespaces, I recommend studying these concepts in this order:

1. **Linux process architecture:** `task_struct`, process creation, threads, PID and TID.
2. **System calls:** `clone()`, `fork()`, `unshare()`, `setns()`.
3. **Namespace internals:** `nsproxy`, `struct cred`, namespace references and lifecycle.
4. **PID namespace internals:** PID allocation, PID translation, namespace hierarchy.
5. **Mount namespace internals:** VFS, mount trees, mount propagation.
6. **Network namespace internals:** network devices, veth pairs, routing and network stacks.
7. **User namespace internals:** UID/GID mappings, capabilities and privilege boundaries.
8. **Container runtime internals:** How `runc`, containerd and Docker create containers.
9. **Container security:** Namespace escape, capabilities, seccomp, LSM and attack surfaces.

My recommendation is to pay particular attention to `task_struct`, `nsproxy`, `struct cred`, and `clone()`. These four concepts provide a foundation for understanding how namespace isolation actually works inside the kernel.

Let's forget Docker, containers, `task_struct`, `nsproxy`, and all the kernel structures for a moment.

I think the missing piece is understanding **why namespaces were invented in the first place**.

You are trying to understand what a namespace actually does, not just memorize its eight types. So let's build the idea from the ground up, then follow what happens inside the Linux kernel and finally look at the C code.

# **1. First, imagine a Linux computer without namespaces**

Suppose you have one Ubuntu server.

You install three applications:

1. Nginx
2. PostgreSQL
3. A Python application

All three applications run on the same Linux kernel.

```
                  UBUNTU SERVER
                       |
                  LINUX KERNEL
                       |
          +------------+------------+
          |            |            |
        Nginx       PostgreSQL    Python App
          |            |            |
          +------------+------------+
                       |
                System Resources
                       |
             +---------+---------+
             |         |         |
           Network   Processes  Filesystem
```

Now let's consider some problems.

### **Problem 1: Process IDs**

Linux identifies processes using process IDs (PIDs).

Suppose:

```
Nginx       PID = 100
PostgreSQL  PID = 200
Python      PID = 300
```

These PIDs belong to the same host-wide process ID environment.

What if you want to run three independent application environments, each believing its main process is PID 1?

Without PID namespaces, you cannot give each of those processes an independent PID hierarchy.

### **Problem 2: Network**

Suppose Nginx listens on:

```
0.0.0.0:8080
```

Now PostgreSQL or another application wants to listen on the same address and port.

On the same network namespace, you generally cannot have two independent listeners binding the same address and port combination.

They share the same networking environment.

### **Problem 3: Hostname**

Your server hostname is:

```
production-server
```

Suppose the Python application wants its hostname to be:

```
python-container
```

Changing the host's hostname changes the hostname environment seen by other processes sharing it.

### **Problem 4: Filesystem**

Suppose your host has:

```
/etc
/home
/var
/usr
```

You want one application to see a completely different root filesystem.

You don't want it to see the host's actual filesystem hierarchy.

Without mount namespace isolation, you cannot independently change the mount view for that application.

**We have a problem: multiple applications need independent environments, but they are sharing one operating system.**

This is the problem namespaces help solve.

# **2. So, what exactly is a namespace?**

Here is the simplest definition:

**A namespace is a kernel-managed isolation mechanism that gives a process a particular view of a system resource.**

Let's understand every part of that sentence.

- **Kernel-managed:** The Linux kernel implements and maintains the isolation.
- **Isolation:** One group of processes can be separated from another.
- **Process:** The isolation applies to processes (and, depending on the namespace, threads and other associated kernel objects).
- **View:** The process sees only the resources and information exposed through its namespace.

Think about a hotel.

A hotel has 100 rooms.

All rooms belong to the same building. They share the same physical infrastructure:

- Electricity infrastructure
- Water infrastructure
- Elevators
- Security systems

But guests in Room 101 cannot automatically see the belongings of guests in Room 102.

The rooms provide separate views and boundaries within the same building.

Similarly:

- One Linux kernel.
- Multiple namespace instances.
- Different process groups.
- Different views of selected resources.

[Ecole Jean XXIII à Nantes : un an de suivi et zoom sur les paramètres de régulation | Cegibat](https://images.openai.com/static-rsc-4/Q1fchZ-8DymkgDcYelepGHKN974DUz2llbbmw6LHKgiMZoIH1xNVLWos1X4VYIKKdupxJlTnNInsmkZWEQm-vvmnFht5_zxQVXpINoyQO65KwanLj0KVcYKfOGkf7OBMkjGjlNvYrQEBT_HUhozV6xIA9euYWC8pNQtBU_KF2r4?purpose=inline)

[cegibat.grdf.fr](https://cegibat.grdf.fr/dossier-techniques/ecole-jean-xxiii-a-nantes-un-an-de-suivi-et-zoom-sur-les-parametres-de-regulation?utm_source=chatgpt.com)

The important distinction:

**A namespace is not a virtual machine. It does not create another Linux kernel. It changes how the existing kernel presents selected resources to processes.**

# **3. What if Linux did not have namespaces?**

This is the most important question.

Without namespaces, Linux would still work perfectly well as a normal operating system. You could run applications, services, databases, and processes.

But isolating multiple independent environments on one kernel would become much harder.

You would have three broad choices:

| Approach         | What happens                                                    |
| ---------------- | --------------------------------------------------------------- |
| No isolation     | Applications share the same global resource views.              |
| Virtual machines | Run separate guest operating systems, each with its own kernel. |
| Namespaces       | Isolate selected resource views while sharing one kernel.       |

Consider this comparison:

**Without namespaces**

**One Linux kernel**

App A

App B

App C

Shared global resource views

**With namespaces**

**One Linux kernel**

**App A**

PID NS A

NET NS A

**App B**

PID NS B

NET NS B

**App C**

PID NS C

NET NS C

Independent resource views where isolation is configured

For example, namespaces allow:

- Multiple applications to use port 8080 in different network namespaces.
- Multiple applications to have a process with PID 1 in different PID namespaces.
- Different applications to have different hostnames.
- Different applications to see different filesystem mount hierarchies.

This is why namespaces are fundamental to Linux containers.

# **4. What is the actual technology or idea behind namespaces?**

There is an important computer science idea here:

**Virtualization through indirection and context-dependent resource lookup.**

Let's break that down.

Imagine a normal C program:

```
#include <stdio.h>
#include <unistd.h>

int main(void)
{
    printf("My PID: %d\n", getpid());

    return 0;
}
```

When you call:

```
getpid();
```

You are asking the operating system:

"Tell me my process ID."

But how does Linux know which PID to return?

The kernel knows which process is currently executing.

It has a reference to that process's kernel data structures.

Conceptually:

```
Your C program
      |
      |
   getpid()
      |
      v
 Linux system call
      |
      v
 Kernel identifies current process
      |
      v
 Looks up PID information
      |
      v
 Returns PID to program
```

Now here comes the interesting part.

The kernel can interpret the same process differently depending on the PID namespace from which it is being viewed.

For example:

```
             One actual kernel process
                       |
                  Internal PID
                     5000
                       |
              +--------+--------+
              |                 |
          Host PID NS       Container PID NS
              |                 |
          Sees PID 5000     Sees PID 1
```

The process itself is not duplicated just to produce these different PID values.

Instead, Linux maintains PID namespace relationships and translates the PID appropriately.

That is the core idea: **the kernel uses the calling process's namespace context when answering operations involving namespace-isolated resources.**

This pattern applies differently to each namespace:

| Operation       | What the kernel considers      |
| --------------- | ------------------------------ |
| `getpid()`      | PID namespace                  |
| `gethostname()` | UTS namespace                  |
| `socket()`      | Network namespace              |
| `mount()`       | Mount namespace                |
| IPC operations  | IPC namespace                  |
| UID/GID checks  | User namespace and credentials |

The important thing to understand is that namespaces are not a special programming language or a separate runtime.

They are implemented using normal kernel mechanisms:

- Kernel structures
- Pointers and references
- System calls
- Resource lookup
- Access-control checks
- Object lifetime management

The Linux kernel documentation describes namespaces as abstractions around global resources that provide isolated instances from the perspective of their member processes.&#x20;

[image](https://www.google.com/s2/favicons?domain=https://www.kernel.org\&sz=32)

kernel.org+1



# **5. Now let's understand what happens inside the code**

Let's build an actual experiment.

Our objective:

We want to change the hostname of one process without changing the hostname of the host machine.

We will use a UTS namespace.

## **Step 1: Normal C program**

First, create a file named `normal.c`.

```

#include <stdio.h>
#include <unistd.h>

int main(void)
{
    char hostname[256];

    gethostname(hostname, sizeof(hostname));

    printf("Process ID: %d\n", getpid());
    printf("Hostname: %s\n", hostname);

    return 0;
}

```

Compile:

```
gcc normal.c -o normal
```

Run:

```
./normal
```

Possible output:

```
Process ID: 1234
Hostname: ubuntu-host
```

What's happening?

1. Your program calls `getpid()`.
2. Your program calls `gethostname()`.
3. These operations obtain information from the kernel.
4. The kernel returns values based on the calling process's environment.

At this point, your process uses the host's UTS namespace.

## **Step 2: Create a new namespace**

Now let's create a new UTS namespace.

We can do this directly from C.

```

#define _GNU_SOURCE

#include <stdio.h>
#include <unistd.h>
#include <sched.h>
#include <string.h>
#include <stdlib.h>

int main(void)
{
    char hostname[256];

    // 1. Create a new UTS namespace.
    if (unshare(CLONE_NEWUTS) == -1) {
        perror("unshare");
        return 1;
    }

    // 2. Change hostname in the new namespace.
    if (sethostname("isolated-app", strlen("isolated-app")) == -1) {
        perror("sethostname");
        return 1;
    }

    // 3. Read hostname.
    if (gethostname(hostname, sizeof(hostname)) == -1) {
        perror("gethostname");
        return 1;
    }

    printf("PID: %d\n", getpid());
    printf("Hostname: %s\n", hostname);

    return 0;
}

```

Compile:

```
gcc namespace.c -o namespace
```

Run:

```
sudo ./namespace
```

Possible output:

```
PID: 2345
Hostname: isolated-app
```

Now check your actual host hostname:

```
hostname
```

It should still be:

```
ubuntu-host
```

What just happened?

You changed the hostname of the process's UTS namespace, not the hostname of the host's UTS namespace.

This is namespace isolation in action.

Note: This example requires appropriate privileges, normally root or the relevant capabilities. It also assumes the kernel supports UTS namespaces.

# **6. What exactly happened inside the Linux kernel?**

This is the part I want you to understand deeply.

When your C program executes:

```
unshare(CLONE_NEWUTS);
```

It does not directly create a new Linux machine.

It requests the kernel to give the calling task a new namespace context.

Let's follow the execution.

**Execution flow**

1. **Your application**
   ```
   unshare(CLONE_NEWUTS);
   ```
   The program requests namespace separation.
2. **System call boundary**

   The C library invokes the Linux `unshare` system call.
3. **Kernel entry**

   Kernel execution enters the `unshare` system-call implementation.
4. **Namespace preparation**

   The kernel allocates and prepares a new namespace context.
5. **Namespace object creation**

   A new UTS namespace object is created, initially based on the previous namespace's settings.
6. **Task association**

   The calling task is associated with the new namespace context.
7. **Return to application**

   `unshare()` returns successfully. The application can now change its namespace's hostname.

Let's examine the important kernel structures.

## **6.1&#x20;**`task_struct`**: Who is executing?**

Linux maintains a kernel structure for each task:

```
struct task_struct {
    // Many fields...

    struct nsproxy *nsproxy;

    // Other fields...
};
```

Think of `task_struct` as the kernel's record of a task.

It contains information about scheduling, process state, relationships, and other execution-related information.

The `nsproxy` pointer connects the task to its namespace context.

## **6.2&#x20;**`nsproxy`**: Which namespace environment?**

Simplified kernel structure:

```
struct nsproxy {
    struct uts_namespace *uts_ns;

    struct ipc_namespace *ipc_ns;

    struct mnt_namespace *mnt_ns;

    struct pid_namespace *pid_ns_for_children;

    struct net *net_ns;

    struct cgroup_namespace *cgroup_ns;

    struct time_namespace *time_ns;
};
```

This is the important connection.

A task has a namespace context.

That context contains references to the namespaces used for different resources.

The actual kernel structure also has reference-counting and lifecycle considerations.

User namespaces are associated separately through task credentials.

## **6.3&#x20;**`uts_namespace`**: Where is the hostname stored?**

Simplified representation:

```
struct uts_namespace {
    struct new_utsname name;
};
```

And:

```
struct new_utsname {
    char sysname[65];
    char nodename[65];
    char release[65];
    char version[65];
    char machine[65];
    char domainname[65];
};
```

The hostname is represented by `nodename`.

Conceptually, we have:

```
task_struct
     |
     v
  nsproxy
     |
     v
  uts_ns
     |
     v
  name
     |
     v
  nodename = "isolated-app"
```

The host's original UTS namespace has its own hostname data.

The newly created namespace has separate hostname data.

Changing one does not change the other.

# **7. The most important part: How does the kernel know which namespace to use?**

Suppose two applications execute the same code:

```
gethostname(hostname, sizeof(hostname));
```

Application A:

```
UTS namespace A
Hostname = production
```

Application B:

```
UTS namespace B
Hostname = testing
```

How does the same system call return different results?

Because the kernel executes the operation in the context of the calling task.

Conceptually, the implementation follows this pattern:

```
// Conceptual pseudocode, not the actual kernel implementation.

int get_current_hostname(char *buffer)
{
    struct task_struct *task = current;

    struct uts_namespace *ns =
        task->nsproxy->uts_ns;

    copy_to_user(buffer, ns->name.nodename);

    return 0;
}
```

Here:

- `current` identifies the currently executing task.
- `task->nsproxy` gives its namespace context.
- `uts_ns` identifies the UTS namespace.
- `nodename` contains the hostname.
- The kernel copies that value to userspace.

The actual kernel implementation uses specific helper functions, locking and user-memory access checks, but this illustrates the underlying idea.

**The same operation produces different results because the kernel consults different namespace objects depending on the calling task.**

This is the key concept.

# **8. How does Linux create and manage these namespace objects?**

There are three important system calls. Understand their differences.

| System call | What it does                                                     |
| ----------- | ---------------------------------------------------------------- |
| `clone()`   | Creates a child process and optionally gives it new namespaces.  |
| `unshare()` | Separates the calling process from selected existing namespaces. |
| `setns()`   | Joins an existing namespace.                                     |

Think of them this way:

```
clone()
    Create a child process with a new namespace.

unshare()
    Give the current process a new namespace.

setns()
    Join another existing namespace.
```

For example:

```
clone(..., CLONE_NEWUTS, ...);
```

Creates a child in a new UTS namespace.

```
unshare(CLONE_NEWUTS);
```

Separates the calling process into a new UTS namespace.

```
setns(fd, CLONE_NEWUTS);
```

Joins an existing UTS namespace referenced by a namespace file descriptor.

These are actual Linux system calls, not Docker-specific functionality.&#x20;

[image](https://www.google.com/s2/favicons?domain=https://www.kernel.org\&sz=32)

kernel.org+1



# **9. Where does Docker fit into this?**

Now you can understand Docker much more easily.

When you execute:

```
docker run -it ubuntu bash
```

Docker does not magically create a separate operating system.

Instead, a container runtime such as `runc` asks the Linux kernel to create an isolated execution environment.

Conceptually:

```
                  DOCKER
                     |
                     v
               containerd
                     |
                     v
                   runc
                     |
                     v
             Linux system calls
                     |
          +----------+----------+
          |          |          |
        clone()    mount()    other setup
          |          |          |
          +----------+----------+
                     |
                     v
                LINUX KERNEL
                     |
          +----------+----------+
          |                     |
       Host environment    Container environment
          |                     |
       Host PID NS           New PID NS
       Host NET NS           New NET NS
       Host MNT NS           New MNT NS
       Host UTS NS           New UTS NS
          |                     |
          |                  Ubuntu Bash
          |                     |
          +---------------------+
                     |
              Same Linux Kernel
```

Docker also configures networking, filesystems, resource limits and security restrictions.

The container's Ubuntu filesystem is not another running Ubuntu kernel. It is a filesystem environment whose processes use the host's Linux kernel.

# **10. The complete mental model**

I want you to remember these five ideas:

1

**Linux has global resources.**

Processes, networking, filesystems, hostnames and other resources are managed by the kernel.

2

**Applications sometimes need isolation.**

They should not necessarily see or modify the same resource environment.

3

**Namespaces provide separate views.**

The kernel maintains different namespace objects and resource contexts.

4

**The kernel uses the current task's context.**

When an application makes a system call, the kernel uses the appropriate namespace to resolve or access the requested resource.

5

**Containers combine these mechanisms.**

Docker and other container runtimes use namespaces alongside cgroups and other kernel security mechanisms.

## **11. Your next practical exercise**

I recommend doing this instead of immediately studying all eight namespaces.

Create a small Linux C project:

```
namespace-learning/
│
├── 01_normal.c
├── 02_uts_namespace.c
├── 03_pid_namespace.c
├── 04_network_namespace.c
├── 05_mount_namespace.c
│
└── README.md
```

Study one namespace at a time.

For each experiment, answer these questions:

1. What resource is normally shared?
2. What changes when a namespace is created?
3. What kernel structure stores or references the namespace?
4. What happens when the application makes a system call?
5. Why can't another namespace see the change?
6. What happens when the process exits?

Useful source material:

- [Linux namespaces manual](https://man7.org/linux/man-pages/man7/namespaces.7.html?utm_source=chatgpt.com)
- [Linux kernel nsproxy.c implementation](https://github.com/torvalds/linux/blob/master/kernel/nsproxy.c?utm_source=chatgpt.com)
- [Linux kernel UTS implementation](https://github.com/torvalds/linux/blob/master/kernel/utsname.c?utm_source=chatgpt.com)
- [runc container runtime source code](https://github.com/opencontainers/runc?utm_source=chatgpt.com)

**One final distinction:** A namespace is not the resource itself, nor is it the application. It is the kernel-managed context that determines which instance or view of a particular resource the application interacts with.

Once this clicks, studying PID namespaces, network namespaces, mount namespaces and eventually Docker's internals becomes much easier.

Let's understand Linux namespaces through actual production scenarios rather than theoretical definitions.

Imagine you are working at a company that runs 100 applications on 10 Linux servers. Different teams deploy different versions of applications, databases, APIs, and background workers.

All these applications need to run independently without interfering with one another.

This is where namespaces become useful.

# **1. Real-world example: Running multiple web applications**

**Scenario:** You have one Ubuntu server hosting three applications.

- Ecuenex frontend — Next.js
- Ecuenex backend — Django
- Another company's application — Node.js

All three applications run on the same Linux kernel.

[From Local SQLite Scripts to a Cloud Platform with GitHub Copilot CLI - DEV Community](https://images.openai.com/static-rsc-4/NeG0tVFwtvxk9nMobEkW5s8MEYxzchf2xr0zkj6MsijSqtXaOSikptrdaPajuVNlnGfdkNYH580K3xPyuD5Wa8y6JebC2nLZYQOGX8h8hJA1dYluTPxRp-esQZKhSEYYfFGNK6PySIi47aVsMHMs0j2ArDswoML6fVHGzhKvaQM?purpose=inline)

[dev.to](https://dev.to/pascal_cescato_692b7a8a20/from-local-sqlite-scripts-to-a-cloud-platform-with-github-copilot-cli-5a5h?utm_source=chatgpt.com)

### **Without namespaces**

Imagine all applications share the same network namespace.

Next.js:

```
0.0.0.0:3000
```

Django:

```
0.0.0.0:8000
```

Node.js:

```
0.0.0.0:3000
```

Problem: Next.js and Node.js cannot independently bind the same address and port in the same network namespace.

You need different ports or additional network configuration.

### **With network namespaces**

```
                  Linux Server
                       |
                  Linux Kernel
                       |
          +------------+------------+
          |            |            |
        NET NS 1     NET NS 2     NET NS 3
          |            |            |
        Next.js       Django       Node.js
          |            |            |
       Port 3000    Port 8000    Port 3000
```

Now Next.js and Node.js can both listen on port 3000 because they operate in different network namespaces.

**Real-world use:** Docker, Kubernetes Pods, microservices and multi-tenant application hosting.

# **2. Real-world example: Running multiple databases**

**Scenario:** A company runs three PostgreSQL environments:

- Production PostgreSQL
- Development PostgreSQL
- Testing PostgreSQL

All three applications need PostgreSQL's default port, 5432.

With separate network namespaces:

```
Production Container
    |
    +---- Network Namespace A
    |
    +---- PostgreSQL :5432


Development Container
    |
    +---- Network Namespace B
    |
    +---- PostgreSQL :5432


Testing Container
    |
    +---- Network Namespace C
    |
    +---- PostgreSQL :5432
```

Each database can listen on port 5432 independently.

The processes also have independent PID and mount namespace views when configured.

**Real-world use:** Database testing, CI/CD pipelines, isolated development environments and database service deployments.

# **3. Real-world example: PID namespace in Docker**

**Scenario:** You run two Ubuntu containers.

Container A:

```
docker run -it ubuntu bash
```

Container B:

```
docker run -it ubuntu bash
```

Inside Container A:

```
ps aux
```

Possible output:

```
PID   COMMAND
1     bash
```

Inside Container B:

```
ps aux
```

Possible output:

```
PID   COMMAND
1     bash
```

Both containers see their own PID 1.

But on the host:

```
ps aux
```

You might see:

```
PID    COMMAND
1      systemd
4200   bash
4300   bash
```

The exact host PIDs will differ.

[Understanding PID Namespaces: The Small Linux Feature Behind Container Process Isolation - DEV Community](https://images.openai.com/static-rsc-4/uzxBJQ6boh-VKrPTzvHnSIuy6Uf8bunTn2bn-Ijq2Y76-ULDxgZdvClOU_nVrZXJ9ejWbOkMufPeBM6U3SADrUjMI9af29DXuVoRrUzfYlPqoXonBBGXCs-wh7hEBk353gGthgWCDJ2sAtgrvYgn0wFhzweqWmaNkgAXAS9g-sc?purpose=inline)

[dev.to](https://dev.to/amirsefati/understanding-pid-namespaces-the-small-linux-feature-behind-container-process-isolation-4odm?utm_source=chatgpt.com)

Think about what this means:

The host sees two separate processes with different host PIDs.

Each container sees its own process as PID 1.

**Why is this useful?**

- Containers can manage their own process trees.
- One container cannot normally inspect processes in another container through its PID namespace.
- Container process management becomes more independent.

# **4. Real-world example: Mount namespace and filesystem isolation**

**Scenario:** You have two applications.

Application A:

```
/etc/app-a/config.json
```

Application B:

```
/etc/app-b/config.json
```

Both applications need different filesystem environments.

Without mount namespace isolation, mount operations can affect the mount view shared with other processes.

With separate mount namespaces:

[Are containers really isolated? (Part 2 — Mount Namespaces) | by Alhousseini Mohamed Sori | Medium](https://images.openai.com/static-rsc-4/xsfkrVVDS073_bW4Vaq3-vVNNoeY7KhUj_wtIhIYNz1Q_y2itAd2Vm-u2b_pMUh1OX3a2emRUGGIX8LX_Jl_EXp2X2dW69Ya4Hb_OYigfm-1NEoSdv_kWEoHyt_m5EhioMMHUbpEIjW3ZfGnJxLTYc_HOHtGtvDleaVUeN2_88Q?purpose=inline)

[medium.com](https://medium.com/%40alhousori2020/are-containers-really-isolated-part-2-mount-namespaces-59866edba66a?utm_source=chatgpt.com)

```
                  Linux Kernel
                       |
              +--------+--------+
              |                 |
          Mount NS A         Mount NS B
              |                 |
           Root FS A          Root FS B
              |                 |
             /etc              /etc
              |                 |
           config A           config B
```

Application A can have its own filesystem mount hierarchy.

Application B can have another.

**Real-world use:**

- Docker container root filesystems.
- Kubernetes container filesystem environments.
- Read-only filesystem configurations.
- Isolated application directories.
- Container image layers.

Remember: Mount namespaces isolate mount views, not the entire underlying storage hardware.

# **5. Real-world example: User namespace and container security**

This is particularly important for cybersecurity.

**Scenario:** An attacker exploits a vulnerability in an application running inside a container.

The application runs as root inside its container.

Does that automatically mean the attacker becomes root on the host?

No.

A properly configured user namespace can map container root to an unprivileged host user.

```
             Container
          User Namespace
                 |
          Container UID 0
             (root)
                 |
                 v
           UID Mapping
                 |
                 v
          Host UID 100000
          (unprivileged)
                 |
                 v
              Host OS
```

The process can have namespace-scoped privileges without automatically receiving equivalent host privileges.

**Real-world use:**

- Rootless Docker.
- Rootless container runtimes.
- Kubernetes user namespace support.
- Multi-tenant container hosting.

Security note: User namespaces reduce some privilege risks but do not guarantee protection against kernel vulnerabilities or unsafe configurations.

# **6. Real-world example: Network namespace in Kubernetes**

Imagine an e-commerce application deployed using Kubernetes.

Your architecture:

```
                  Kubernetes Cluster
                         |
                  Worker Node (Linux)
                         |
                    Linux Kernel
                         |
             +-----------+-----------+
             |                       |
          Pod A                   Pod B
             |                       |
       Network Namespace       Network Namespace
             |                       |
       +-----+------+          +-----+------+
       |            |          |            |
     Frontend     Sidecar    Backend      Sidecar
       |            |          |            |
       +------------+          +------------+
```

An important Kubernetes detail:

**Containers within the same Pod normally share one network namespace.**

This means:

- They share the Pod's IP address.
- They share the same port space.
- They can communicate through `localhost`.
- They share the Pod's network interfaces.

Different Pods normally have different network namespaces.

For example:

```
Frontend Pod:
IP = 10.244.1.10

Backend Pod:
IP = 10.244.1.11

Database Pod:
IP = 10.244.1.12
```

These addresses are illustrative.

This is how Kubernetes networking builds on Linux network namespaces.

# **7. Real-world example: UTS namespace and hostname isolation**

Imagine you host 20 customer applications on one server.

Each customer wants their own hostname.

```
Host:
production-server

Container A:
customer-a

Container B:
customer-b

Container C:
customer-c
```

Each container can have its own hostname.

For example:

```
hostname
```

Inside Container A:

```
customer-a
```

Inside Container B:

```
customer-b
```

This is made possible by UTS namespaces.

**Real-world use:** Container identity, isolated environments, testing and application deployment.

# **8. Real-world example: IPC namespace**

Imagine two different applications using shared memory.

Application A creates a System V shared memory segment.

Application B also creates a shared memory segment.

Without IPC isolation, both applications operate in the same IPC resource environment and could potentially access each other's IPC objects if they know the identifiers and have sufficient permissions.

With separate IPC namespaces:

```
              Linux Kernel
                   |
          +--------+--------+
          |                 |
        IPC NS A          IPC NS B
          |                 |
      Shared Memory A   Shared Memory B
      Message Queue A   Message Queue B
      Semaphores A      Semaphores B
```

This provides isolation between their namespace-specific IPC resources.

**Real-world use:** Multi-tenant applications, containerized databases and applications using System V IPC.

# **9. Real-world example: Cgroup namespace**

Imagine you run a company hosting platform.

You have three customers:

| Customer   | CPU limit | Memory limit |
| ---------- | --------- | ------------ |
| Customer A | 2 CPUs    | 2 GB         |
| Customer B | 4 CPUs    | 4 GB         |
| Customer C | 1 CPU     | 1 GB         |

Cgroups enforce these resource limits.

Cgroup namespaces provide a different view of the cgroup hierarchy.

```
              Linux Kernel
                   |
                Cgroups
                   |
          +--------+--------+
          |        |        |
        Group A  Group B  Group C
          |        |        |
        2 CPU    4 CPU    1 CPU
        2 GB     4 GB     1 GB
          |        |        |
        App A    App B    App C
```

Notice the difference:

- Cgroups control resource consumption.
- Cgroup namespaces isolate how the cgroup hierarchy is presented.

They work together, but they are not the same technology.

# **10. Summary: Where each namespace is used in production**

| Namespace | Real-world application                            |
| --------- | ------------------------------------------------- |
| PID       | Independent process trees in Docker               |
| Network   | Independent container networking                  |
| Mount     | Container root filesystems                        |
| UTS       | Independent container hostnames                   |
| IPC       | Isolated shared memory and message queues         |
| User      | Rootless containers and privilege isolation       |
| Cgroup    | Isolated cgroup hierarchy views                   |
| Time      | Clock-offset isolation for testing and containers |

# **11. Let's make this practical: Try these experiments**

You can run these on Ubuntu.

**Your Linux namespace lab**

0/5 completed

UTS namespace

Create an isolated hostname environment.

sudo unshare --uts bash

PID namespace

Create an isolated process ID environment.

sudo unshare --pid --fork --mount-proc bash

Network namespace

Create an isolated network environment.

sudo ip netns add test-ns && sudo ip netns exec test-ns ip addr

Mount namespace

Create an isolated mount environment.

sudo unshare --mount bash

Inspect namespaces

See the namespace references belonging to your shell.

ls -l /proc/self/ns/

Reset checklist

Note: These commands require appropriate privileges. The network namespace experiment creates a persistent namespace named `test-ns`; remove it afterward with `sudo ip netns delete test-ns`. Each experiment should ideally be run independently.

## **12. One challenge to test your understanding**

Suppose you have two Docker containers:

```
Container A:
    Network namespace A
    PID namespace A
    Application A

Container B:
    Network namespace B
    PID namespace B
    Application B
```

Answer these questions:

1. Can both containers listen on port 8080?
2. Can both containers have a process with PID 1?
3. If Container A changes its hostname, does Container B's hostname change?
4. Are they running separate Linux kernels?
5. Can Container A consume all the host's RAM just because it has its own PID namespace?

**Knowledge check**

5/5 answered

**1. Can both containers listen on port 8080?**

Yes, because they have separate network namespaces

No, because they share one kernel

**Correct**

Separate network namespaces have separate port spaces.

**2. Can both containers have PID 1?**

Yes, each PID namespace has its own PID hierarchy

No, PID 1 must be unique across the host

**Correct**

PID values are interpreted within their PID namespace.

**3. If A changes its hostname, does B's hostname change?**

Yes

No, if they have separate UTS namespaces

**Incorrect**

Each UTS namespace has its own hostname.

**4. Are they running separate Linux kernels?**

Yes

No, they share the host kernel

**Correct**

Namespaces isolate resource views, not kernels.

**5. Can A consume all host RAM just because it has a PID namespace?**

Yes

No, PID isolation does not impose memory limits

**Correct**

Memory limits require cgroup resource controls, not PID namespaces.

Check my answers

**Your score: 4/5**

My suggestion: Start with the first three examples (PID, network and mount namespaces). These are especially valuable for understanding how Docker and Kubernetes work internally.