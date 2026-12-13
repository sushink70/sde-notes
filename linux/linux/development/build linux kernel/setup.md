You're in the kernel source root, so here's the standard build flow on Ubuntu/Debian.

**1. Install build dependencies**
```bash
sudo apt update
sudo apt install build-essential libncurses-dev bison flex libssl-dev libelf-dev \
  bc dwarves pahole zstd python3 rsync cpio kmod
```
Since the tree has a `rust/` directory, Rust support is available but optional. You don't need it unless you enable it in config.

**2. Configure**

The easiest approach is to start from your running kernel's config:
```bash
cp /boot/config-$(uname -r) .config
make olddefconfig
```
Use `make localmodconfig` instead if you want a much smaller, faster build, since it only includes modules currently loaded on your VM. Run it after `lsmod`-relevant hardware is active.

To tweak options interactively:
```bash
make menuconfig
```

**3. Fix Ubuntu-specific cert issues (common failure)**

If the build fails with a missing `canonical-certs.pem` / `canonical-revoked-certs.pem` error:
```bash
scripts/config --disable SYSTEM_TRUSTED_KEYS
scripts/config --disable SYSTEM_REVOCATION_KEYS
scripts/config --set-str SYSTEM_TRUSTED_KEYS ""
scripts/config --set-str SYSTEM_REVOCATION_KEYS ""
```
Optionally also `scripts/config --disable DEBUG_INFO_BTF` if you hit BTF/pahole errors, and `scripts/config --disable DEBUG_INFO` to cut build time and disk usage.

**4. Build**
```bash
make -j$(nproc)
```
Expect anywhere from ~20 minutes to a few hours depending on your VM's cores and config. A full distro config can need 20-30 GB of disk, so check `df -h` first.

**5. Install**
```bash
sudo make modules_install
sudo make install
```
This installs modules to `/lib/modules/`, copies the kernel to `/boot`, and runs `update-initramfs` and `update-grub` automatically on Ubuntu.

**6. Reboot and verify**
```bash
sudo reboot
# after boot:
uname -r
```
If it doesn't show up, hold **Shift** (BIOS) or **Esc** (UEFI) at boot to reach the GRUB menu, then pick it under "Advanced options". If you hit a problem, you can always boot your old kernel from there.

**Alternative: build a .deb package** (cleaner to install and uninstall)
```bash
make -j$(nproc) bindeb-pkg
sudo dpkg -i ../linux-image-*.deb ../linux-headers-*.deb
```

**Tips for a VMware VM**
- Give the VM plenty of cores and RAM (4+ GB) to speed up the build.
- Make sure virtio/VMware drivers (`VMWARE_VMCI`, `VMXNET3`, `VMWARE_PVSCSI`, `DRM_VMWGFX`) stay enabled, or the kernel may not boot or have networking. Starting from your existing `/boot/config-*` handles this.
- If Secure Boot is enabled in the VM, an unsigned custom kernel won't boot, so disable Secure Boot in the VM's firmware settings.

If you get an error during any step, paste the last ~20 lines of output and I'll help sort it out.

I'll read both of your notes first so the setup matches them.

I read both notes. Your notes assume a Dell host running a KVM guest. You're now inside VMware, so the mapping changes:

| Notes | Your setup now |
|---|---|
| Dell G3 host (build, edit, GDB) | Your VMware VM (build and edit here) |
| `netlab` KVM guest (crashable test target) | Nested QEMU/KVM guest inside the VMware VM |

I keep the same workflow (build, boot a disposable guest, trace, debug). I changed three things for a small VM:

- **Config:** a lean `defconfig` plus fragments instead of the full Ubuntu config. It builds in minutes instead of hours.
- **Debugging:** the QEMU GDB stub (`-s`) instead of KGDB over serial. It needs no extra setup.
- **Rust:** enabled from the start, since it's one of your four subsystems.

## Step 0: VMware VM settings (power off, then edit)

- 4+ vCPUs, 8 GB RAM, and 60 GB or more disk (debug builds are large).
- Processors → tick **Virtualize Intel VT-x/EPT or AMD-V/RVI**. This gives you nested KVM.
- Take a snapshot called `clean` before you start.

## Step 1: Dependencies, including the Rust toolchain

```bash
sudo apt update
sudo apt install -y build-essential libncurses-dev bison flex libssl-dev libelf-dev \
  bc dwarves zstd cpio rsync kmod git gdb cscope universal-ctags bear \
  clang lld llvm libclang-dev \
  qemu-system-x86 cpu-checker busybox-static \
  bpftrace trace-cmd tcpdump tshark strace

# Rust, pinned to what this kernel expects
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
. ~/.cargo/env
cd ~/Documents/linux-7.3.5
rustup override set $(scripts/min-tool-version.sh rustc)
rustup component add rust-src clippy rustfmt
cargo install --locked --version $(scripts/min-tool-version.sh bindgen) bindgen-cli

export LLVM=1          # put this in ~/.bashrc too; mixing compilers forces full rebuilds
make rustavailable     # must say "Rust is available!"
kvm-ok                 # must say KVM acceleration can be used
```

If `kvm-ok` fails, the nested-virtualization checkbox in Step 0 didn't take effect.

## Step 2: Track your changes with git

```bash
git init && git add -A && git commit -qm "vanilla linux-7.3.5"
```

Later you can clone the stable tree or `net-next` for real history and patch work. The tarball is fine for now.

## Step 3: Configure for net, IPC, Rust and security

```bash
make defconfig
make kvm_guest.config

scripts/config \
  --set-str LOCALVERSION "-netlab" \
  -e MODULES -e DEBUG_KERNEL -e DEBUG_FS -e MAGIC_SYSRQ \
  -d DEBUG_INFO_NONE -e DEBUG_INFO_DWARF5 -e DEBUG_INFO_BTF -e GDB_SCRIPTS \
  -e KALLSYMS -e KALLSYMS_ALL -d RANDOMIZE_BASE \
  -e FTRACE -e FUNCTION_TRACER -e FUNCTION_GRAPH_TRACER -e DYNAMIC_FTRACE \
  -e KPROBES -e KPROBE_EVENTS -e DYNAMIC_DEBUG \
  -e BPF_SYSCALL -e BPF_JIT -e BPF_EVENTS \
  -e NET_NS -e VETH -e BRIDGE -e TUN -e DUMMY -e NETFILTER -e NF_CONNTRACK \
  -e NF_TABLES -e NET_SCHED -e NET_CLS_ACT -e NET_CLS_BPF -e NET_ACT_BPF -e VIRTIO_NET \
  -e SYSVIPC -e POSIX_MQUEUE -e UNIX -e IO_URING \
  -e SECURITY -e SECCOMP -e SECCOMP_FILTER -e SECURITY_LANDLOCK -e SECURITY_YAMA \
  -e SECURITY_LOCKDOWN_LSM -e BPF_LSM -e AUDIT -e KEYS \
  -e STACKPROTECTOR_STRONG -e HARDENED_USERCOPY -e KFENCE \
  --set-str LSM "landlock,lockdown,yama,bpf" \
  -e RUST -e SAMPLES -e SAMPLES_RUST -m SAMPLE_RUST_MINIMAL -m SAMPLE_RUST_MISC_DEVICE

make olddefconfig
grep -E '^CONFIG_(RUST|BPF_LSM|SECURITY_LANDLOCK|DEBUG_INFO_BTF)=' .config
```

If `CONFIG_RUST` is missing from that output, run `make menuconfig` and look under General setup → Rust support. The menu shows why it's greyed out, usually a toolchain version problem.

Add `KASAN`, `PROVE_LOCKING` and `UBSAN` later. They're valuable for bug-hunting but slow everything down, so use a separate build dir with `O=` when you do.

## Step 4: Build and index for your editor

```bash
time make -j$(nproc)
make rust-analyzer                                  # rust-project.json for Rust navigation
scripts/clang-tools/gen_compile_commands.py         # compile_commands.json for clangd
```

## Step 5: Boot it in nested QEMU

This reuses your initramfs approach and adds modules, tracing mounts and networking.

```bash
file $(which busybox)    # should say "statically linked"
mkdir -p ~/netlab/initramfs/{bin,sbin,proc,sys,dev,tmp,etc}
cp $(which busybox) ~/netlab/initramfs/bin/
~/netlab/initramfs/bin/busybox --install -s ~/netlab/initramfs/bin

cat > ~/netlab/initramfs/init <<'EOF'
#!/bin/busybox sh
mount -t proc none /proc
mount -t sysfs none /sys
mount -t devtmpfs none /dev
mount -t debugfs none /sys/kernel/debug
mount -t tracefs none /sys/kernel/tracing
ip link set lo up
ip link set eth0 up
ip addr add 10.0.2.15/24 dev eth0
ip route add default via 10.0.2.2
echo "netlab: $(uname -r)"
exec /bin/sh
EOF
chmod +x ~/netlab/initramfs/init

# Put your modules (including the Rust samples) into the initramfs
make modules_install INSTALL_MOD_PATH=$HOME/netlab/initramfs INSTALL_MOD_STRIP=1
(cd ~/netlab/initramfs && find . | cpio -H newc -o --quiet | gzip > ../initramfs.cpio.gz)

qemu-system-x86_64 -enable-kvm -cpu host -smp 4 -m 2G \
  -kernel arch/x86/boot/bzImage -initrd ~/netlab/initramfs.cpio.gz \
  -append "console=ttyS0 nokaslr loglevel=7" \
  -netdev user,id=n0 -device virtio-net-pci,netdev=n0 \
  -nographic -s            # add -S to freeze at boot until GDB attaches
```

Quit QEMU with `Ctrl+A`, then `X`. Inside the guest, try `insmod /lib/modules/*/kernel/samples/rust/rust_minimal.ko`, then `dmesg`. That's your first Rust kernel module.

**Debugging from a second terminal:**

```bash
echo "add-auto-load-safe-path $HOME/Documents/linux-7.3.5" >> ~/.gdbinit
gdb vmlinux -ex "target remote :1234"
(gdb) hbreak start_kernel      # use hbreak, not break, this early in boot
(gdb) c
(gdb) lx-dmesg                 # kernel GDB helpers: lx-ps, lx-lsmod, lx-symbols
```

## Step 6 (optional): boot it directly in this VMware VM

Snapshot first. A defconfig kernel lacks the VMware drivers (vmxnet3, pvscsi, vmwgfx), so for this route use your distro config instead and apply the same `scripts/config` lines on top. For a mostly-working boot:

```bash
cp /boot/config-$(uname -r) .config
scripts/config --set-str SYSTEM_TRUSTED_KEYS "" --set-str SYSTEM_REVOCATION_KEYS ""
make olddefconfig && make -j$(nproc) bindeb-pkg
```

## Where to start in each subsystem

| Area | Read | Experiment |
|---|---|---|
| **Net** | `net/core/skbuff.c`, `net/ipv4/tcp*.c`, `net/core/dev.c` | `bpftrace` kprobes, tracepoints (`events/net`, `events/tcp`), `tools/testing/selftests/net` |
| **IPC** | `ipc/` (shm, msg, sem, mqueue), `fs/pipe.c`, `net/unix/`, `io_uring/` | `ipcs`, `ipcmk`, tracing `do_shmat`, `tools/testing/selftests/ipc` |
| **Rust** | `Documentation/rust/`, `rust/kernel/`, `samples/rust/` | Modify `rust_minimal.rs`, rebuild only that module, `insmod` it in QEMU |
| **Security** | `security/` (landlock, yama), `kernel/seccomp.c`, `security/commoncap.c` | `tools/testing/selftests/{landlock,seccomp}`, write a BPF LSM program |

## Things in your notes to adjust for 7.3.5

- **Function names drift between versions.** For example, `__sys_sendto` and virtio-net's `start_xmit` may be inlined or renamed. Run `grep -n` in your tree before adding probes or kprobes. Elixir (bootlin) with the 7.3 tag works too.
- **Prefer `/sys/kernel/tracing` over `/sys/kernel/debug/tracing`.** It's the modern path, and my init script mounts both.
- **`CONFIG_FRAME_POINTER` isn't needed on x86.** The default ORC unwinder gives good backtraces, and GDB uses DWARF anyway.
- **Use KGDB only if you want to learn KGDB itself.** For everything else, the QEMU stub is simpler and can stop the kernel before it boots.

What are your VM's vCPU count, RAM and free disk? That decides whether you should add KASAN now or wait, and how long the first build will take.

Run these in order. If one fails, fix it before moving on.

**1. Resources (VMware settings and inside the VM)**
```bash
nproc                          # want 4+
free -h                        # want 8 GB+ (4 GB works but builds slowly)
df -h ~                        # want 40 GB+ free
```

**2. OS and architecture**
```bash
lsb_release -d                 # Ubuntu 24.04 expected
uname -m                       # x86_64 (this guide assumes it; arm64 would change the QEMU commands)
```

**3. Nested virtualization (needed for fast QEMU)**
```bash
grep -Ec '(vmx|svm)' /proc/cpuinfo    # must be > 0
sudo apt install -y cpu-checker && kvm-ok
```
If this fails, tick **Virtualize Intel VT-x/EPT or AMD-V/RVI** in VMware, with the VM powered off. Without it QEMU still works but runs 10-50x slower.

**4. Source tree and version**
```bash
cd ~/Documents/linux-7.3.5
head -5 Makefile               # VERSION = 7, PATCHLEVEL = 3, SUBLEVEL = 5
ls rust samples/rust           # confirm Rust support exists in this tree
```

**5. Toolchain versions**
```bash
gcc --version
clang --version
make --version | head -1
pahole --version
scripts/min-tool-version.sh rustc      # the Rust version this kernel wants
scripts/min-tool-version.sh bindgen
```
After the Rust install from Step 1, confirm:
```bash
rustc --version                # should match min-tool-version output
bindgen --version
export LLVM=1 && make rustavailable
```

**6. Safety net**
- Take the VMware snapshot (`clean`) now, before building anything.
- Confirm you can still reach the VM via VMware's console, not only SSH, in case a kernel doesn't boot.

**7. Network access**
```bash
curl -sI https://sh.rustup.rs | head -1
curl -sI https://crates.io | head -1
```
Both need to return a response, since rustup and `cargo install bindgen-cli` pull from them.

**8. Sanity check that the build works at all (optional, about 10 minutes)**
```bash
make defconfig && time make -j$(nproc) vmlinux 2>&1 | tail -3
```
This catches missing packages early. It also shows how long a build will take on your VM.

Paste the output of checks 1, 3, 4 and 5 and I'll tell you if anything needs fixing. Most failures come from missing nested virtualization or Rust version mismatches.

Version-wise this looks good. Here is what your output tells me.

**Confirmed OK**
- **Kernel:** 7.3.5, and the `rust/` and `samples/rust/` trees are present.
- **gcc 15.2 and clang 21.1.8:** both are newer than the kernel's minimums, so no problem.
- **make 4.4.1 and pahole 1.31:** fine.
- **bindgen 0.72.1:** meets the 0.71.1 minimum.
- **rustc 1.99.1:** that is the latest stable, and it is newer than the minimum.

**Things to clear up**
1. **The `rustc 1.85.0` line.** `scripts/min-tool-version.sh rustc` prints only a bare version number, with no `rustc` prefix. So that line was probably `rustc --version` from the old system Rust (Ubuntu's apt package), and 1.99.1 is the rustup one. Confirm which `rustc` you are actually using:
   ```bash
   which rustc bindgen          # both should be under ~/.cargo/bin
   scripts/min-tool-version.sh rustc
   ```
2. **Your OS isn't 24.04.** gcc 15 suggests Ubuntu 25.10 or similar. Nothing breaks. Just ignore any "24.04" assumptions I made.
3. **Newer than minimum is usually fine.** If the Rust build later fails on odd compiler errors, pin to the minimum with `rustup override set $(scripts/min-tool-version.sh rustc)`.

**Still missing from your output (these matter most)**
```bash
nproc; free -h; df -h ~
grep -Ec '(vmx|svm)' /proc/cpuinfo      # must be > 0
sudo apt install -y cpu-checker && kvm-ok
rustup component add rust-src clippy rustfmt
export LLVM=1 && make rustavailable     # must say "Rust is available!"
```

Also take the VMware snapshot before building. Please paste those results. If `make rustavailable` passes and `kvm-ok` is happy, we move on to Step 2 (git baseline) and Step 3 (config).

Nearly everything passes. The `rustavailable` failure is only because you ran it from `~`, not the kernel tree.

**Passing**
- **CPU and RAM:** 8 vCPUs and 15 GB, plenty for a build.
- **Disk:** 155 GB free, so there's room for debug builds, KASAN builds and several kernels.
- **Nested virtualization:** `kvm-ok` reports KVM acceleration can be used, so QEMU will be fast.
- **OS:** Ubuntu 26.04.1 LTS, which explains gcc 15 and clang 21. The guide still applies.
- **Rust components:** `rust-src`, `clippy` and `rustfmt` are installed.

**Run this from the kernel directory**
```bash
cd ~/Documents/linux-7.3.5
export LLVM=1
which rustc bindgen          # both should be under ~/.cargo/bin
make rustavailable           # want: "Rust is available!"
```

If it prints a failure, the message says what's wrong. Likely causes:
- **`bindgen` can't find libclang.** Fix: `sudo apt install libclang-dev`, or `export LIBCLANG_PATH=/usr/lib/llvm-21/lib`.
- **A `rustc` version mismatch.** Fix: `rustup override set $(scripts/min-tool-version.sh rustc)` inside the tree.

**Then**
1. Take the VMware snapshot `clean`.
2. Run Step 2 (`git init`, baseline commit).
3. Run Step 3 (config). With 8 cores and 15 GB RAM, KASAN is affordable later in a separate `O=` build dir.

Paste the `make rustavailable` output and we'll go from there.

Rust is available, so every prerequisite check has passed. `bindgen` comes from `/usr/bin` (the apt package), not `~/.cargo/bin`. That's fine because `rustavailable` accepted it, and it's version 0.72.1, above the 0.71.1 minimum.

Do these in order.

**1. Snapshot.** In VMware, take a snapshot named `clean`.

**2. Git baseline (a few minutes)**
```bash
cd ~/Documents/linux-7.3.5
git init -q && git add -A && git commit -qm "vanilla linux-7.3.5"
```

**3. Configure**
```bash
export LLVM=1
echo 'export LLVM=1' >> ~/.bashrc

make defconfig
make kvm_guest.config

scripts/config \
  --set-str LOCALVERSION "-netlab" \
  -e MODULES -e DEBUG_KERNEL -e DEBUG_FS -e MAGIC_SYSRQ \
  -d DEBUG_INFO_NONE -e DEBUG_INFO_DWARF5 -e DEBUG_INFO_BTF -e GDB_SCRIPTS \
  -e KALLSYMS -e KALLSYMS_ALL -d RANDOMIZE_BASE \
  -e FTRACE -e FUNCTION_TRACER -e FUNCTION_GRAPH_TRACER -e DYNAMIC_FTRACE \
  -e KPROBES -e KPROBE_EVENTS -e DYNAMIC_DEBUG \
  -e BPF_SYSCALL -e BPF_JIT -e BPF_EVENTS \
  -e NET_NS -e VETH -e BRIDGE -e TUN -e DUMMY -e NETFILTER -e NF_CONNTRACK \
  -e NF_TABLES -e NET_SCHED -e NET_CLS_ACT -e NET_CLS_BPF -e NET_ACT_BPF -e VIRTIO_NET \
  -e SYSVIPC -e POSIX_MQUEUE -e UNIX -e IO_URING \
  -e SECURITY -e SECCOMP -e SECCOMP_FILTER -e SECURITY_LANDLOCK -e SECURITY_YAMA \
  -e SECURITY_LOCKDOWN_LSM -e BPF_LSM -e AUDIT -e KEYS \
  -e STACKPROTECTOR_STRONG -e HARDENED_USERCOPY -e KFENCE \
  --set-str LSM "landlock,lockdown,yama,bpf" \
  -e RUST -e SAMPLES -e SAMPLES_RUST -m SAMPLE_RUST_MINIMAL -m SAMPLE_RUST_MISC_DEVICE

make olddefconfig
grep -E '^CONFIG_(RUST|BPF_LSM|SECURITY_LANDLOCK|DEBUG_INFO_BTF|DEBUG_INFO_DWARF5|SAMPLE_RUST_MINIMAL|NET_CLS_BPF)=' .config
```

Expected: all eight lines appear, with `CONFIG_SAMPLE_RUST_MINIMAL=m`. If any are missing, paste the output. A missing symbol usually means a dependency isn't met, and I'll tell you which.

**4. Build** (probably 20-40 minutes with debug info on 8 cores)
```bash
time make -j$(nproc) 2>&1 | tee ~/build.log
```

If it fails, paste the last 30 lines: `tail -30 ~/build.log`. Common first-build failures are BTF/pahole or Rust bindgen errors, and both are quick fixes.

When the build finishes, check for `arch/x86/boot/bzImage` and `vmlinux`. Then we do Step 5, building the initramfs and booting in QEMU.

That one line creates a git repository in the kernel tree and saves the untouched source as your first commit. It's your baseline. After you edit anything, you can see and undo your changes.

**What each part does**

| Part | Effect |
|---|---|
| `git init -q` | Creates a hidden `.git/` directory in `linux-7.3.5/`, making it a repo. `-q` suppresses output. |
| `git add -A` | Stages every file in the tree (about 90,000 files) for the commit. |
| `git commit -qm "vanilla linux-7.3.5"` | Saves a snapshot of all staged files with that message. `-m` sets the message and `-q` keeps it quiet. |

`&&` means each command runs only if the previous one succeeded.

**Why do it before building or editing**
- `git diff` shows exactly what you changed, for example after adding a probe in `net/ipv4/tcp_output.c`.
- `git diff > my-change.patch` turns your edits into a patch file, as in your notes.
- `git checkout -- <file>` or `git restore <file>` undoes a bad edit instantly.
- It gives you a clean "before" state for comparison.

**Things to know**
- **It takes a few minutes and about 1.5 to 2 GB of disk** in `.git/`. You have 155 GB free, so that's fine.
- **Build output isn't committed.** The kernel ships a `.gitignore` that excludes `.config`, `*.o`, `vmlinux` and similar files, so later builds won't clutter `git status`.
- **It may ask for your identity.** If you see `Please tell me who you are`, run this and then repeat the commit:
  ```bash
  git config --global user.name "Your Name"
  git config --global user.email "you@example.com"
  ```
- **It has no upstream history.** This is just your local snapshot of a tarball, so `git log` shows one commit and there's no `git blame` on kernel code. Later you can clone the real kernel tree if you want history and to prepare patches for submission.
- **It's safe and reversible.** It changes nothing in your source files. To undo it entirely, run `rm -rf .git`.

The kernel built in about 4 minutes, so the build setup works and you can rebuild quickly from here.

**1. Confirm the artifacts, including the Rust modules**
```bash
cd ~/Documents/linux-7.3.5
ls -lh arch/x86/boot/bzImage vmlinux
ls samples/rust/*.ko                # want rust_minimal.ko and rust_misc_device.ko
grep -c warning ~/build.log         # just to see if anything noisy appeared
```
If the `.ko` files are missing, tell me before continuing. It would mean the Rust samples didn't get enabled.

**2. Build the initramfs** (this is Step 5 from before)
```bash
file $(which busybox)               # should say "statically linked"
mkdir -p ~/netlab/initramfs/{bin,sbin,proc,sys,dev,tmp,etc}
cp $(which busybox) ~/netlab/initramfs/bin/
~/netlab/initramfs/bin/busybox --install -s ~/netlab/initramfs/bin

cat > ~/netlab/initramfs/init <<'EOF'
#!/bin/busybox sh
mount -t proc none /proc
mount -t sysfs none /sys
mount -t devtmpfs none /dev
mount -t debugfs none /sys/kernel/debug
mount -t tracefs none /sys/kernel/tracing
ip link set lo up
ip link set eth0 up
ip addr add 10.0.2.15/24 dev eth0
ip route add default via 10.0.2.2
echo "netlab: $(uname -r)"
exec /bin/sh
EOF
chmod +x ~/netlab/initramfs/init

make modules_install INSTALL_MOD_PATH=$HOME/netlab/initramfs INSTALL_MOD_STRIP=1
(cd ~/netlab/initramfs && find . | cpio -H newc -o --quiet | gzip > ../initramfs.cpio.gz)
ls -lh ~/netlab/initramfs.cpio.gz
```

**3. Boot it**
```bash
qemu-system-x86_64 -enable-kvm -cpu host -smp 4 -m 2G \
  -kernel arch/x86/boot/bzImage -initrd ~/netlab/initramfs.cpio.gz \
  -append "console=ttyS0 nokaslr loglevel=7" \
  -netdev user,id=n0 -device virtio-net-pci,netdev=n0 \
  -nographic -s
```
Exit with `Ctrl+A`, then `X`.

**4. Smoke tests inside the guest**
```sh
uname -r                                  # 7.3.5-netlab
ip addr                                   # eth0 with 10.0.2.15
ping -c2 10.0.2.2                         # reaches QEMU's virtual gateway
insmod /lib/modules/*/kernel/samples/rust/rust_minimal.ko
dmesg | tail                              # your first Rust kernel module output
rmmod rust_minimal
cat /sys/kernel/security/lsm              # landlock,lockdown,yama,bpf (+ capability)
```

If a `modules_install` step reports an error, or `insmod` says `Exec format error` or `Invalid module format`, paste the output. That usually means the modules and the kernel image came from different builds.

Once those pass, take a VMware snapshot called `built-and-boots`. Then we can do the first real experiment: attach GDB with `-S` and break at `start_kernel`, or add a probe in `net/`.

You don't need to do anything special. Kbuild is already incremental, and the 4-minute build was the one-time cost. After this, `make` recompiles only the files that changed and anything that depends on them.

**How it knows what to rebuild**

Every `.o` has a hidden `.cmd` file listing the exact compiler command, every header it includes, and every `CONFIG_` option it uses. `make` compares timestamps and recompiles an object only if its `.c` file, one of its headers, or one of its config options changed.

| You change | What recompiles |
|---|---|
| `net/ipv4/tcp_output.c` | Just that one file |
| A header only a few files use | Those files |
| `include/net/tcp.h` | Everything that includes it (many files, and that's correct) |
| A `CONFIG_` option | Only files that reference that option |

**The edit loop**

```bash
# 1. See what you touched
git status --short
git diff --stat

# 2. Fast syntax check: compile only the file you edited (seconds)
make net/ipv4/tcp_output.o

# 3. Rebuild just the bootable kernel (recompiles changed files, relinks vmlinux)
make -j$(nproc) bzImage

# 4. Boot it
qemu-system-x86_64 -enable-kvm -cpu host -smp 4 -m 2G \
  -kernel arch/x86/boot/bzImage -initrd ~/netlab/initramfs.cpio.gz \
  -append "console=ttyS0 nokaslr" \
  -netdev user,id=n0 -device virtio-net-pci,netdev=n0 -nographic -s
```

- **`make net/ipv4/`** compiles every changed file in that directory but does not relink `vmlinux`, so there's no new bootable kernel. It's good for checking that your edits compile.
- **`make bzImage`** skips building modules. The full `make` also rebuilds modules, which is fine but unnecessary for ipv4 work.
- **Boot without rebuilding the initramfs.** QEMU loads `bzImage` fresh from `-kernel` each time. Rebuild the initramfs only if you changed a module (`.ko`) or the init script.

**The link step can't be skipped**

Most of `net/ipv4` is built in (`=y`), not a module. After any change, `vmlinux` must be relinked, and with debug info and BTF that takes maybe 20-60 seconds. That is the floor for built-in code. You can't make it faster without hot-patching.

Faster options:
- **Disable BTF while you iterate.** `scripts/config -d DEBUG_INFO_BTF && make olddefconfig`. BTF generation is the slowest part of the link. You lose some bpftrace features, so re-enable it when you need them.
- **Use ccache.** `sudo apt install ccache`, then `export CC="ccache clang"` (keep `LLVM=1`). It helps when you switch branches or revert changes, not for first-time compiles.
- **Learn on a module.** If you write a loadable module or change a Rust sample, only that `.ko` rebuilds and you `insmod` it with no reboot. That's the fastest loop of all.

**Things that trigger a full rebuild (avoid them)**
- `make clean` or `make mrproper`
- Dropping `LLVM=1` from one build (it's in your `~/.bashrc` now)
- Editing `.config` carelessly. Use `scripts/config` followed by `make olddefconfig`, and the rebuild stays targeted.
- Changing `LOCALVERSION`, which regenerates version files and relinks.

To see exactly what a build will do before running it, use `make -j$(nproc) bzImage 2>&1 | grep -E '^\s+(CC|LD|AR)'` after your edit. You'll see only the changed files get compiled.

It's **three separate commands**, one per line. The second one contains a pipeline inside a subshell, so it looks bigger than it is.

**Command 1: install the modules into the initramfs folder**
```bash
make modules_install INSTALL_MOD_PATH=$HOME/netlab/initramfs INSTALL_MOD_STRIP=1
```
- It copies every built `.ko` module (including the Rust samples) into `~/netlab/initramfs/lib/modules/7.3.5-netlab/`.
- `INSTALL_MOD_PATH` redirects the install into your initramfs folder. Without it, `make modules_install` would write to `/lib/modules/` on the VMware VM itself and need sudo.
- `INSTALL_MOD_STRIP=1` strips debug info from the installed copies, which keeps the initramfs small. Your unstripped `vmlinux` and build tree stay intact for GDB.
- It also runs `depmod`, which generates the dependency files `modprobe` needs.

**Command 2: pack the folder into a bootable archive**
```bash
(cd ~/netlab/initramfs && find . | cpio -H newc -o --quiet | gzip > ../initramfs.cpio.gz)
```
This one has several pieces:
- `( ... )` runs in a subshell, so the `cd` doesn't change your current directory.
- `cd ~/netlab/initramfs && ...` goes into the folder, then runs what follows only if that worked.
- `find .` lists every file and directory.
- `cpio -H newc -o --quiet` reads that list and writes an archive in `newc` format, the only format the kernel's initramfs loader accepts.
- `gzip` compresses it.
- `> ../initramfs.cpio.gz` saves the result as `~/netlab/initramfs.cpio.gz`, one level up from the folder.

The `|` characters feed each command's output into the next one: `find | cpio | gzip`.

**Command 3: check the result**
```bash
ls -lh ~/netlab/initramfs.cpio.gz
```
This only prints the file's size, so you can confirm it was created and isn't empty. Expect a few MB.

**When to rerun them**

You need commands 1 and 2 only when a module or the init script changes. For `net/ipv4` edits that are built in (`=y`), the new code lives inside `bzImage`, so you can skip them and just reboot QEMU with the new `bzImage`.

The kernel is fine. The panic comes from your initramfs: `/init` ran, then exited, and PID 1 is never allowed to exit.

**Reading the panic**
- `Attempted to kill init! exitcode=0x00007f00` means init exited with status `0x7f00 >> 8 = 127`. In a shell, 127 means "command not found".
- `ORIG_RAX: 0xe7` is the `exit_group` syscall, so init exited on its own.
- The boot reached userspace in about 0.7 s. Your kernel, QEMU and KVM are all working.

**Likely cause**

`busybox --install -s <dir>` creates symlinks whose target is the *absolute host path* of the binary, for example `sh -> /home/iamcloud/netlab/initramfs/bin/busybox`. That path doesn't exist inside the guest. So `mount`, `ip` and the final `exec /bin/sh` all fail with "not found", and the script falls off the end with 127.

**Confirm**
```bash
ls -l ~/netlab/initramfs/bin/sh
```
If it shows an arrow into `/home/iamcloud/...`, that's the problem. You'd also see `mount: not found` lines earlier in the boot output, above the part you pasted.

**Fix: recreate the symlinks as relative links**
```bash
cd ~/netlab/initramfs/bin
find . -type l -delete
for t in $(./busybox --list); do ln -sf busybox "$t"; done
ls -l sh mount ip          # want: sh -> busybox, etc.

cd ~/netlab/initramfs
find . | cpio -H newc -o --quiet | gzip > ../initramfs.cpio.gz
```

Then boot again with the same QEMU command from the kernel directory. You should get a `netlab: 7.3.5-netlab` banner and a `/ #` prompt.

**If it still panics**

Paste the first 20 lines of boot output from the point where userspace starts, just after `Run /init as init process`. The messages there will name the failing command. Check `file ~/netlab/initramfs/bin/busybox` as well. It must say "statically linked". A dynamic binary would fail differently, with a `Failed to execute /init` message instead.

The error is only a path problem. You ran QEMU from `~`, and `arch/x86/boot/bzImage` is relative to the kernel tree, so QEMU couldn't find it.

**Fix: run it from the kernel directory**
```bash
cd ~/Documents/linux-7.3.5
qemu-system-x86_64 -enable-kvm -cpu host -smp 4 -m 2G \
  -kernel arch/x86/boot/bzImage -initrd ~/netlab/initramfs.cpio.gz \
  -append "console=ttyS0 nokaslr" \
  -netdev user,id=n0 -device virtio-net-pci,netdev=n0 -nographic -s
```

**Or make it work from anywhere with absolute paths.** Save this once as a script:
```bash
cat > ~/netlab/run.sh <<'EOF'
#!/bin/bash
KDIR=$HOME/Documents/linux-7.3.5
exec qemu-system-x86_64 -enable-kvm -cpu host -smp 4 -m 2G \
  -kernel $KDIR/arch/x86/boot/bzImage -initrd $HOME/netlab/initramfs.cpio.gz \
  -append "console=ttyS0 nokaslr ${EXTRA}" \
  -netdev user,id=n0 -device virtio-net-pci,netdev=n0 -nographic -s $@
EOF
chmod +x ~/netlab/run.sh
~/netlab/run.sh              # normal boot
~/netlab/run.sh -S           # freeze at start, wait for GDB
```

**Before booting, make sure you applied the symlink fix** from my last message and then rebuilt the archive. Your `initramfs.cpio.gz` is 1.3 MB, which doesn't tell me whether it was rebuilt. Check:
```bash
ls -l ~/netlab/initramfs/bin/sh      # want: sh -> busybox   (not a /home/... path)
```
If it still points to `/home/iamcloud/...`, redo the symlink loop and the `cpio` repack from that message.

You should then see the `netlab: 7.3.5-netlab` banner and a shell prompt. Paste the output if it panics again.

Use `Ctrl+C` once your shell has a controlling terminal, which it doesn't yet. Your `init` ends with `exec /bin/sh`, so the shell runs as PID 1 with no controlling TTY, and the serial console has no foreground process group to send `SIGINT` to.

**Right now, in the running guest**
- Next time, limit the pings: `ping -c 4 8.8.8.8`
- Or run it in the background and kill it: `ping 8.8.8.8 &`, then `kill $!`
- If you're stuck, `Ctrl+A` then `X` quits QEMU. This is safe, since the guest is disposable.

**Permanent fix: give the shell a controlling terminal**

In `~/netlab/initramfs/init`, change the last line from:
```sh
exec /bin/sh
```
to:
```sh
exec setsid cttyhack /bin/sh
```
Then repack and reboot:
```bash
cd ~/netlab/initramfs
find . | cpio -H newc -o --quiet | gzip > ../initramfs.cpio.gz
~/netlab/run.sh
```
`setsid` starts a new session and `cttyhack` attaches the console as its controlling TTY. Busybox provides both. After this, `Ctrl+C` stops `ping`, and job control (`Ctrl+Z`, `fg`) also works.

**If ping shows no replies**

QEMU's user-mode networking (`-netdev user`) only forwards ICMP if the host allows unprivileged ping sockets. Check on the VMware VM:
```bash
cat /proc/sys/net/ipv4/ping_group_range     # "1 0" means disabled
sudo sysctl -w net.ipv4.ping_group_range="0 2147483647"
```
Without that, `ping 8.8.8.8` hangs with no replies, but `ping 10.0.2.2` (QEMU's gateway) still works. TCP and UDP traffic aren't affected. For testing the net stack, a `wget` or `nc` to the host works just as well.

bpftrace and bcc are userspace programs. Your kernel only needs the right config options, and the tools run in the guest's userspace. Your busybox initramfs can't realistically host them (no libc, LLVM or Python), so the practical fix is to give the QEMU guest a real Ubuntu root filesystem and boot your custom kernel on it. Tools installed on the VMware VM can't help, because they would trace the VM's own Ubuntu kernel instead of your custom one.

## 1. Add the missing kernel options (incremental rebuild)

You already have BPF, kprobes and BTF. Add uprobes, perf events and kernel headers (bcc can read headers from `/sys/kernel/kheaders.tar.xz`, so you don't need a source tree in the guest):

```bash
cd ~/Documents/linux-7.3.5
scripts/config -e UPROBE_EVENTS -e PERF_EVENTS -m IKHEADERS
make olddefconfig
make -j$(nproc)
grep -E '^CONFIG_(DEBUG_INFO_BTF|BPF_EVENTS|KPROBE_EVENTS|UPROBE_EVENTS|IKHEADERS)=' .config
```

## 2. Build an Ubuntu root filesystem image

```bash
sudo apt install -y debootstrap e2fsprogs
cd ~/netlab
truncate -s 10G rootfs.img
mkfs.ext4 -q rootfs.img
mkdir -p mnt && sudo mount -o loop rootfs.img mnt

sudo debootstrap --include=systemd-sysv,kmod,iproute2,iputils-ping,curl,netcat-openbsd,tcpdump,strace,trace-cmd,bpftrace,bpfcc-tools,ca-certificates,vim-tiny \
  $(lsb_release -cs) mnt http://archive.ubuntu.com/ubuntu

sudo chroot mnt /bin/bash -c '
echo root:root | chpasswd
echo netlab > /etc/hostname
mkdir -p /etc/systemd/network
printf "[Match]\nName=en* eth*\n[Network]\nDHCP=yes\n" > /etc/systemd/network/20-wired.network
systemctl enable systemd-networkd
rm -f /etc/resolv.conf; echo "nameserver 10.0.2.3" > /etc/resolv.conf
'
```

Install your kernel's modules into the image (this includes `kheaders` and the Rust samples), then unmount:

```bash
cd ~/Documents/linux-7.3.5
make modules_install INSTALL_MOD_PATH=/tmp/modstage INSTALL_MOD_STRIP=1
sudo mkdir -p ~/netlab/mnt/usr/lib/modules
sudo cp -a /tmp/modstage/lib/modules/. ~/netlab/mnt/usr/lib/modules/
sudo umount ~/netlab/mnt
```

Always unmount before booting QEMU. Booting an image that's still mounted can corrupt it.

## 3. Boot it

```bash
cat > ~/netlab/run-full.sh <<'EOF'
#!/bin/bash
KDIR=$HOME/Documents/linux-7.3.5
exec qemu-system-x86_64 -enable-kvm -cpu host -smp 4 -m 4G \
  -kernel $KDIR/arch/x86/boot/bzImage \
  -drive file=$HOME/netlab/rootfs.img,format=raw,if=virtio \
  -append "root=/dev/vda rw console=ttyS0 nokaslr" \
  -netdev user,id=n0 -device virtio-net-pci,netdev=n0 \
  -nographic -s "$@"
EOF
chmod +x ~/netlab/run-full.sh
~/netlab/run-full.sh
```

Log in as `root` with password `root`. Exit QEMU with `Ctrl+A`, then `X`. Real systemd gives you a proper TTY, so `Ctrl+C` works.

## 4. Verify the tools inside the guest

```bash
uname -r                                   # 7.3.5-netlab
ls /sys/kernel/btf/vmlinux                 # BTF present, so bpftrace can read struct fields
bpftrace -l 'kprobe:tcp_*' | head
bpftrace -e 'tracepoint:syscalls:sys_enter_openat { printf("%s %s\n", comm, str(args->filename)); }'

modprobe kheaders                          # bcc uses this for headers
execsnoop-bpfcc                            # Ubuntu names bcc tools with a -bpfcc suffix
tcpconnect-bpfcc
```

If a bcc tool fails to compile, bpftrace is the more reliable tool on a brand-new kernel, because it relies on BTF and not on header compatibility. Try bpftrace first, and treat bcc as a bonus.

## 5. The daily loop from now on

- **Built-in code edits (e.g. `net/ipv4`):** run `make -j$(nproc) bzImage`, then reboot with `run-full.sh`. QEMU loads `bzImage` fresh each time, so the image doesn't change.
- **Module edits (or a new kernel config):** rebuild, repeat the `modules_install` and `cp` step above, and unmount.
- **Changes inside the guest persist** in `rootfs.img`, so packages you install stay. Back it up before experiments: `cp ~/netlab/rootfs.img ~/netlab/rootfs.base.img`.

Your busybox initramfs and `run.sh` stay useful for the fastest boot tests and for GDB early-boot work.

That worked. The `/proc/ is not mounted` warning is expected inside a plain `chroot` and is harmless here. The "Created symlink" lines are `systemctl enable` succeeding, so the root password, hostname, DHCP network config and DNS are all in the image.

**Optional: avoid a slow boot.** `systemd-networkd-wait-online` was enabled, and it can stall boot for up to two minutes if the network isn't ready. Disable it:
```bash
sudo chroot mnt /bin/bash -c 'systemctl disable systemd-networkd-wait-online.service' 2>/dev/null
```

**Next, from the kernel tree**

First, if you haven't done the config step yet, add the extra options (this is quick):
```bash
cd ~/Documents/linux-7.3.5
scripts/config -e UPROBE_EVENTS -e PERF_EVENTS -m IKHEADERS
make olddefconfig
make -j$(nproc)
```

Then install the modules into the image, unmount, and boot:
```bash
make modules_install INSTALL_MOD_PATH=/tmp/modstage INSTALL_MOD_STRIP=1
sudo mkdir -p ~/netlab/mnt/usr/lib/modules
sudo cp -a /tmp/modstage/lib/modules/. ~/netlab/mnt/usr/lib/modules/
sudo umount ~/netlab/mnt
~/netlab/run-full.sh
```

**Don't skip `umount`.** If the image is still mounted when QEMU opens it, the filesystem can be corrupted. Confirm with `mount | grep netlab` (should print nothing).

**Inside the guest**
- Log in as `root` with password `root`.
- Check `uname -r` (should be `7.3.5-netlab`) and `ip -br addr` (should show an `eth0` address like `10.0.2.15`).
- Then try `bpftrace -l 'kprobe:tcp_*' | head`.

If the boot hangs or panics with `VFS: Unable to mount root fs`, paste the last 20 lines. The usual causes are missing virtio-blk or ext4 support built in (`kvm_guest.config` should provide both) or a wrong `root=` device.

That's a typo: `he` should be `head`. Rerun it:

```bash
bpftrace -l 'kprobe:tcp_*' | head
```

The fact that you're at a `root@netlab:~#` prompt means the full setup works: your custom kernel booted the Ubuntu rootfs, systemd started, and bash is running with job control.

**Quick checks while you're in there**
```bash
uname -r                       # 7.3.5-netlab
ls /sys/kernel/btf/vmlinux     # BTF present
bpftrace -l 'kprobe:tcp_*' | wc -l    # a count of hundreds means kprobes work
bpftrace -l 'tracepoint:tcp:*'        # the built-in TCP tracepoints
```

**First real trace.** In one terminal tab, run:
```bash
bpftrace -e 'kprobe:tcp_sendmsg { printf("%s pid=%d size=%d\n", comm, pid, arg2); }'
```
Then generate traffic from a second session. QEMU's serial console is single-session, so the easiest way is to background the trace:
```bash
bpftrace -e 'kprobe:tcp_sendmsg { printf("%s pid=%d size=%d\n", comm, pid, arg2); }' &
curl -s http://example.com > /dev/null
kill %1
```
You should see one or more `curl pid=... size=...` lines.

If `bpftrace -l` prints errors about missing BTF or kprobes, paste them. That would mean one of the config options didn't take effect, and I'll tell you which.

The kernel is fine. Two separate things are missing, and each has a small fix.

## 1. bcc: `xz` isn't installed in the guest

The error is `tar ... xz: Cannot exec`. bcc extracts the kernel headers from `/sys/kernel/kheaders.tar.xz`, which your kernel provides (`modprobe kheaders` succeeded). The minimal rootfs just has no `xz`. The `chdir(.../build)` error is only bcc noting the fallback path. Fix it inside the guest:

```bash
apt update && apt install -y xz-utils
execsnoop-bpfcc
```

If `apt update` can't reach the network, check `ip -br addr` and `ping -c1 10.0.2.2`. Brand-new kernels can still trip up bcc's header compile, so if bcc fails with C compile errors after this, use bpftrace for that job. BTF-based bpftrace is the more reliable tool here.

## 2. bpftrace: syscall tracepoints need `CONFIG_FTRACE_SYSCALLS`

`tracepoint:syscalls:*` exists only when that option is on, and the defconfig doesn't set it. kprobes work (your `tcp_*` list proves it). Until you rebuild, a stopgap:
```bash
bpftrace -e 'kprobe:do_sys_openat2 { printf("%s %s\n", comm, str(arg1)); }'
```

## Rebuild once with the fix

Your kernel release string is `7.3.5-netlab-g2df620873640`. The `-g<hash>` comes from git, and it will gain `-dirty` as soon as you edit source. Then the module directory in the guest no longer matches and `modprobe` breaks. While you're rebuilding, turn that suffix off so the release is always `7.3.5-netlab`.

1. **Shut down the guest first.** Run `poweroff` inside it.
2. **On the VMware VM:**
```bash
cd ~/Documents/linux-7.3.5
scripts/config -e FTRACE_SYSCALLS -d LOCALVERSION_AUTO
make olddefconfig
make -j$(nproc)
uname -r >/dev/null; make -s kernelrelease      # want: 7.3.5-netlab

rm -rf /tmp/modstage
make modules_install INSTALL_MOD_PATH=/tmp/modstage INSTALL_MOD_STRIP=1
sudo mount -o loop ~/netlab/rootfs.img ~/netlab/mnt
sudo rm -rf ~/netlab/mnt/usr/lib/modules/7.3.5-netlab-g*
sudo cp -a /tmp/modstage/lib/modules/. ~/netlab/mnt/usr/lib/modules/
sudo umount ~/netlab/mnt
```
3. **Boot again** with `~/netlab/run-full.sh` and test:
```bash
bpftrace -l 'tracepoint:syscalls:sys_enter_open*'
bpftrace -e 'tracepoint:syscalls:sys_enter_openat { printf("%s %s\n", comm, str(args->filename)); }'
```

After this, ordinary source edits only need `make -j$(nproc) bzImage` plus a reboot, because the release string stays stable and the modules keep matching.

You already have a serial console. `console=ttyS0` plus QEMU's stdio is the serial port you've been logging in on. This setup adds three things: a log file, a second port for KGDB, and `Ctrl+C` going to the guest instead of QEMU. Then the kernel-level testing loop.

## 1. Better serial setup

Replace your launcher:

```bash
cat > ~/netlab/run-full.sh <<'EOF'
#!/bin/bash
KDIR=$HOME/Documents/linux-7.3.5
exec qemu-system-x86_64 -enable-kvm -cpu host -smp ${SMP:-4} -m 4G \
  -kernel $KDIR/arch/x86/boot/bzImage \
  -drive file=$HOME/netlab/rootfs.img,format=raw,if=virtio \
  -append "root=/dev/vda rw console=ttyS0,115200n8 earlyprintk=serial,ttyS0,115200 loglevel=7 nokaslr ${EXTRA}" \
  -netdev user,id=n0 -device virtio-net-pci,netdev=n0 \
  -display none \
  -chardev stdio,mux=on,id=con0,signal=off,logfile=$HOME/netlab/console.log \
  -serial chardev:con0 -mon chardev=con0 \
  -serial tcp::4555,server=on,wait=off \
  -no-reboot -s "$@"
EOF
```

- **`ttyS0`** is the interactive console. It's also saved to `~/netlab/console.log`, which is useful for panics that scroll away.
- **`signal=off`** sends `Ctrl+C` to the guest. QEMU exit is still `Ctrl+A`, then `X`.
- **`earlyprintk`** shows messages before the console driver loads.
- **`-no-reboot`** makes a panic stop QEMU instead of looping.
- **`ttyS1`** is a second serial port on `localhost:4555`, reserved for KGDB.
- **`-s`** opens QEMU's GDB stub on `:1234`. You already have this one, and it's the one to use first.

## 2. GDB on the live kernel

You don't need KGDB for this. The QEMU stub stops the whole VM from outside, even in early boot. Use `SMP=1` while stepping so threads don't hop CPUs.

```bash
# terminal 1
SMP=1 ~/netlab/run-full.sh

# terminal 2 (on the VMware VM)
cd ~/Documents/linux-7.3.5
echo "add-auto-load-safe-path $PWD" >> ~/.gdbinit      # one time
gdb vmlinux -ex "target remote :1234"
(gdb) break tcp_sendmsg
(gdb) continue
```

Generate traffic in the guest without needing internet:
```bash
nc -l 9000 &
echo hello | nc 127.0.0.1 9000
```

GDB stops inside the kernel. Inspect it:
```gdb
(gdb) bt                                   # how execution got here
(gdb) p size                               # bytes the app sent
(gdb) p *(struct tcp_sock *)sk             # full TCP state
(gdb) p ((struct tcp_sock *)sk)->snd_cwnd
(gdb) next                                 # step; use "finish" to run until return
(gdb) lx-ps                                # kernel helper commands
(gdb) lx-dmesg
```
Some values will show `<optimized out>` because the kernel is built with `-O2`. Use `bt` and values higher in the stack, or step forward until the variable is live. Use `hbreak` for early boot (e.g. `hbreak start_kernel`) and start QEMU with `EXTRA=""` plus the `-S` flag, which `run-full.sh` forwards via `"$@"`: `~/netlab/run-full.sh -S`.

## 3. ftrace: the real call tree of one operation

In the guest:
```bash
cd /sys/kernel/tracing
echo 0 > tracing_on; echo > trace
echo function_graph > current_tracer
echo tcp_sendmsg > set_graph_function
echo 1 > tracing_on
nc -l 9000 & sleep 1; echo hello | nc 127.0.0.1 9000
echo 0 > tracing_on
head -80 trace
```
This shows which kernel functions ran, with timings, for exactly one send. Reset with `echo nop > current_tracer`.

## 4. bpftrace on kernel functions

This is kernel-level tracing too, since you read kernel arguments and struct fields:
```bash
bpftrace -e 'kprobe:tcp_sendmsg { printf("%s size=%lu cwnd=%u\n", comm, arg2, ((struct tcp_sock *)arg0)->snd_cwnd); }'
```

## 5. Panics and oopses

Crash the kernel on purpose to practice reading the output:
```bash
echo c > /proc/sysrq-trigger
```
QEMU stops, and the whole trace is in `console.log`. Decode addresses into file and line numbers on the host:
```bash
cd ~/Documents/linux-7.3.5
scripts/decode_stacktrace.sh vmlinux < ~/netlab/console.log | less
```
You can also attach GDB after a hang and run `lx-dmesg`.

## 6. Optional: KGDB over the second serial port

Only needed if you want to learn KGDB itself. Enable it in the kernel (relink only):
```bash
scripts/config -e KGDB -e KGDB_SERIAL_CONSOLE -e KGDB_KDB
make olddefconfig && make -j$(nproc) bzImage
```
Boot with the parameter:
```bash
EXTRA="kgdboc=ttyS1,115200" ~/netlab/run-full.sh
```
In the guest, run `echo g > /proc/sysrq-trigger`. The kernel freezes. On the host:
```bash
gdb vmlinux -ex "target remote :4555"
```
Use this only to learn KGDB. The QEMU stub in section 2 does everything it does here, and it's easier.

## 7. Automated kernel tests

- **kselftest:** `make -C tools/testing/selftests TARGETS="net ipc landlock seccomp" install INSTALL_PATH=/tmp/kst`. Copy `/tmp/kst` into the rootfs image and run `./run_kselftest.sh` in the guest. Some tests need extra options or tools, and the output says which.
- **KUnit:** `./tools/testing/kunit/kunit.py run --arch=x86_64 --kunitconfig=<dir>` runs in-kernel unit tests. For a first look, try `--kunitconfig=lib/kunit`.

## A good first experiment

1. Set `break tcp_sendmsg` in GDB and note `size` for `echo hello | nc`. It should be 6 bytes, including the newline.
2. Run the ftrace graph from section 3 and find the same send in the call tree.
3. Add a `trace_printk("my_probe: size=%zu\n", size);` at the top of `tcp_sendmsg` in `net/ipv4/tcp.c`. Run `make -j$(nproc) bzImage` and reboot. Read it back with `cat /sys/kernel/tracing/trace`.

That covers the whole loop: observe it, change it, observe it again.

Your five areas mostly share one kernel, so the base setup stays. Virt is the one that needs new setup, because it means running KVM inside your guest. Below are the config additions, the launcher changes, the per-area workflow, and how to get nested KVM working.

## 1. Add config for virt, IPC and security

```bash
cd ~/Documents/linux-7.3.5
scripts/config \
  -e VIRTUALIZATION -m KVM -m KVM_INTEL -m KVM_AMD \
  -m VHOST_NET -m VHOST_VSOCK -e VSOCKETS -m VIRTIO_VSOCKETS \
  -e NAMESPACES -e IPC_NS -e PID_NS -e USER_NS -e UTS_NS -e WATCH_QUEUE \
  -e FORTIFY_SOURCE -e SLAB_FREELIST_HARDENED -e INIT_ON_ALLOC_DEFAULT_ON \
  -e DEBUG_KMEMLEAK -e UBSAN -e UBSAN_BOUNDS
make olddefconfig
grep -E '^CONFIG_(KVM|KVM_INTEL|VHOST_NET|VIRTIO_VSOCKETS|IPC_NS|WATCH_QUEUE)=' .config
make -j$(nproc)
```

- **KVM as modules (`=m`)** lets you edit KVM code, rebuild just those modules, and `rmmod`/`modprobe` them with no reboot (as long as no VM is running).
- **`olddefconfig` silently drops options whose dependencies aren't met.** Always grep afterwards, as above. If something is missing, paste the grep output and I'll find the dependency.
- **For SELinux or AppArmor**, add the symbol and also add the LSM name to the `LSM` string, or it stays inactive.

## 2. Launcher: share the source tree and expose nested virtualization

Add two lines to `~/netlab/run-full.sh` (before the `-s "$@"` line):

```bash
  -virtfs local,path=$KDIR,mount_tag=ksrc,security_model=none \
```
`-cpu host` is already there and passes VMX through.

In the guest, mount the share and load modules straight from your build tree:
```bash
mkdir -p /ksrc && mount -t 9p -o trans=virtio ksrc /ksrc
insmod /ksrc/samples/rust/rust_minimal.ko
```
This is the fastest loop for anything built as a module: rebuild on the VMware VM, then `rmmod`/`insmod` in the guest. The guest and host both run the same Ubuntu release, so the selftest binaries you build on the host also run in the guest.

## 3. Virt: run KVM inside your guest

You'll have three levels: VMware (L0), Ubuntu VM (L1), your custom-kernel QEMU guest (L2), and VMs you start inside L2 (L3).

Check each level:
```bash
# On the VMware VM (L1)
cat /sys/module/kvm_intel/parameters/nested      # want Y (or 1)

# In your guest (L2)
grep -c vmx /proc/cpuinfo                        # want > 0
modprobe kvm_intel && ls /dev/kvm
apt install -y qemu-system-x86                   # needs network in the guest
```
Your earlier `grep` count of 16 for 8 CPUs suggests an Intel host (the extra `vmx flags` lines), but check on your own machine.

Expect L3 to be slow, since there are three virtualization layers. It's still fine for developing and testing KVM logic. Inside L2, boot a tiny L3 guest with your kernel's own bzImage:

```bash
qemu-system-x86_64 -enable-kvm -m 512 -kernel /ksrc/arch/x86/boot/bzImage \
  -append "console=ttyS0 nokaslr" -nographic
```

Debugging KVM itself works from the host GDB. Load the module symbols with `lx-symbols` after the modules load, then `break vmx_vcpu_run` or `break kvm_vcpu_ioctl`.

## 4. Per-area workflow

| Area | Read | Observe | Selftests |
|---|---|---|---|
| **Net** | `net/core`, `net/ipv4`, `drivers/net/virtio_net.c` | `events/net`, `events/tcp`, bpftrace kprobes | `TARGETS=net` |
| **Virt** | `virt/kvm`, `arch/x86/kvm`, `drivers/vhost`, `drivers/virtio`, `net/vmw_vsock` | `events/kvm` (VM exits), `trace-cmd`, `perf kvm stat` | `TARGETS=kvm` (needs `/dev/kvm`) |
| **IPC** | `ipc/` (sem, msg, shm, mqueue), `fs/pipe.c`, `net/unix`, `io_uring/` | `bpftrace -l 'kprobe:*shm*'`, `syscalls:sys_enter_msgsnd` | `TARGETS="ipc mqueue futex pidfd"` |
| **Security** | `security/` (landlock, yama, bpf LSM), `kernel/seccomp.c` | `/sys/kernel/security/lsm`, audit log | `TARGETS="landlock seccomp capabilities bpf"` |
| **Rust** | `rust/kernel`, `samples/rust`, `Documentation/rust` | `dmesg`, GDB (Rust symbols work) | KUnit and doctests |

Run selftests from the shared tree:
```bash
# host
make -C tools/testing/selftests TARGETS="landlock seccomp ipc" -j$(nproc)
# guest
cd /ksrc/tools/testing/selftests && ./run_kselftest.sh -c landlock
```
Some tests skip themselves when options are missing, and the output says which.

## 5. Keep your configs separate

Hardening work needs KASLR on, and bug-hunting needs KASAN. Neither fits your debugging build (KASLR off). Builds take about 4 minutes, so switching to out-of-tree builds costs you very little right now:

```bash
make mrproper                          # one time: wipes .config and build files
export KO=~/kbuild/netlab && mkdir -p $KO
make O=$KO defconfig kvm_guest.config
# re-run the scripts/config blocks with: scripts/config --file $KO/.config ...
make O=$KO olddefconfig && make O=$KO -j$(nproc)
```
Then `~/kbuild/kasan` and `~/kbuild/hardened` can be separate directories with their own configs. Your run scripts would point at `$KO/arch/x86/boot/bzImage` and `$KO/vmlinux`. It's optional. Skip it if you'd rather keep one build for now, but it's much easier to do now than later.

## 6. Rust fits into the other areas

- **Rust + net:** `rust/kernel/net/` and `drivers/net/phy/*_rust.rs` show how a driver is written in Rust.
- **Rust + virt:** a PCI sample driver (`samples/rust/rust_driver_pci.rs`) can bind to a QEMU test device. Check the sample's ID table, then add the matching `-device` to your launcher.
- **Rust + IPC:** Android Binder has a Rust implementation under `drivers/android/`. Check `make menuconfig` for the option.

## Where to start

I'd start with virt, since it's the one thing that needs extra setup. Do the config block, rebuild, boot, and get `/dev/kvm` working in the guest. Then trace one VM exit with `trace-cmd record -e kvm` while the L3 guest boots. Which area do you want a first exercise in after that?

Print statements aren't wrong, but they're the last resort. Kernel developers mostly use tracing, sanitizers that catch bugs automatically, and GDB. Printing is slow to iterate on, changes timing, and needs a rebuild and reboot for every question.

## The standard toolkit, by the question you're asking

| Question | Tool |
|---|---|
| What path did execution take? | ftrace `function_graph`, `trace-cmd` |
| What were the arguments or state at that point? | bpftrace/kprobes, tracepoints, GDB |
| Why did it crash? | oops decoding (`decode_stacktrace.sh`), GDB `lx-dmesg`, `addr2line` |
| Is memory being corrupted or leaked? | KASAN, KFENCE, KMEMLEAK, UBSAN |
| Is there a locking or race bug? | lockdep (`PROVE_LOCKING`), KCSAN |
| Is it slow? | `perf`, ftrace latency tracers |
| When did it break? | `git bisect` |
| Does my change behave correctly? | kselftest, KUnit, syzkaller |

## 1. Tracing: the daily driver

Use existing tracepoints first, since they cost nothing when off:
```bash
trace-cmd record -e tcp -e net -e sock curl -s http://example.com >/dev/null
trace-cmd report | head -50
```
Use `function_graph` to see the call tree (covered earlier). If you need to log something from your own code, use `trace_printk()`, not `printk()`. It writes to the ftrace ring buffer, is fast enough for hot paths, and doesn't flood the console. For permanent hooks in your code, define a real tracepoint (see `include/trace/events/` for examples). That is the form maintainers expect in patches.

## 2. GDB: stop the world and look

This is the closest thing to a normal debugger, and you already have it (`-s` plus `gdb vmlinux`). Use `SMP=1`, set a breakpoint, and inspect with `bt`, `p *sk`, `lx-ps`. A caveat on this kernel: `-O2` means some variables show `<optimized out>`. Look up the stack or step forward to a point where the variable is live.

## 3. Sanitizers: let the kernel find the bug

This is the biggest gap in your current config, and the highest-value addition for security and memory work. Add these in a separate build (they slow things down):

```bash
scripts/config -e KASAN -e KASAN_GENERIC -e KASAN_INLINE \
  -e UBSAN -e UBSAN_BOUNDS -e PROVE_LOCKING -e DEBUG_ATOMIC_SLEEP \
  -e DEBUG_LIST -e DEBUG_KMEMLEAK -e SLUB_DEBUG_ON -e KCSAN
make olddefconfig && make -j$(nproc)
```
KASAN and KCSAN can't be enabled together in one kernel, so pick one per build. Skip KCSAN until you're hunting races. KFENCE (already enabled) is a cheap, sampling version of KASAN that you can leave on.

What you get: a use-after-free, out-of-bounds, double free, lock-order inversion or sleeping-in-atomic bug produces a precise report at the moment it happens, instead of a mysterious crash minutes later.

Try it: write a tiny module (or add one temporary line) that reads one byte past a `kmalloc(8)` buffer, and read the KASAN report. It teaches you the report format, which you'll see constantly.

## 4. Reading a crash

On an oops or panic, `console.log` has the trace. Convert addresses to file and line:
```bash
scripts/decode_stacktrace.sh vmlinux < ~/netlab/console.log
```
Find the first `RIP:` line and the `Call Trace`. The bug is usually in the top few frames. A `WARNING:` is a failed assertion (`WARN_ON`), not a crash, and it's often your first hint.

## 5. Test for regressions

- **kselftest** for existing subsystem tests (`tools/testing/selftests/{net,ipc,landlock,seccomp}`).
- **KUnit** for in-kernel unit tests: `./tools/testing/kunit/kunit.py run`.
- **syzkaller** is the fuzzer that finds most kernel bugs. It's heavier to set up, so leave it until you're writing patches you want to harden.

## 6. `git bisect`: find which change broke it

When something worked before and doesn't now, this beats reading code. It needs real kernel history, not your tarball repo:
```bash
git bisect start; git bisect bad; git bisect good v7.3
# build, boot, test, then mark good or bad; repeat about 10 times
```
This is a good reason to clone the real kernel tree before you start writing patches.

## 7. When printing is the right tool

- Quick, one-off, "did this branch execute?" checks: `trace_printk` is fine.
- Permanent diagnostics in submitted code: `pr_debug()` / `dev_dbg()`, enabled at runtime with dynamic debug (`echo 'file net/ipv4/tcp.c +p' > /sys/kernel/debug/dynamic_debug/control`).
- Never `pr_info` in a hot path (it floods the console and changes timing).

## A practical order for any bug

1. **Reproduce it** in the QEMU guest, ideally with a small script.
2. **Run a sanitizer build** (KASAN plus lockdep). Many bugs end here.
3. **Trace** with ftrace or bpftrace to see the path and arguments.
4. **GDB** to stop at the suspect point and inspect state.
5. **`trace_printk` or a tracepoint** only for the one thing you still can't see.
6. **Write a selftest** that reproduces it, so it stays fixed.

If you want, we can set up the sanitizer build next, using the `O=` approach so it doesn't disturb your current build, and deliberately trigger a KASAN report to see what one looks like.

Partly yes, but the serial console is only a byte stream. By default the kernel doesn't read it. Input goes to the tty layer, which hands it to a userspace shell, and the kernel itself only prints to it. So "talking to the kernel" over serial means one of three paths where the kernel consumes the input itself:

| Path | What it is |
|---|---|
| **KDB** | A real command shell built into the kernel, reachable over serial with no userspace at all |
| **Magic SysRq** | Single-key kernel commands (dump tasks, show memory, crash, reboot) |
| **Your own module** | Code you write that does the work, with the output visible on the serial console |

## Part A: KDB, a shell inside the kernel

Enable it (a small relink):
```bash
cd ~/Documents/linux-7.3.5
scripts/config -e KGDB -e KGDB_SERIAL_CONSOLE -e KGDB_KDB --set-val KDB_DEFAULT_ENABLE 0x1
make olddefconfig && make -j$(nproc) bzImage
```

Boot with kdb on the same serial port you already use:
```bash
EXTRA="kgdboc=ttyS0,115200 kgdbwait" ~/netlab/run-full.sh
```
`kgdbwait` drops you into `[0]kdb>` early in boot. To enter KDB later on a running system, press `Ctrl+A`, then `b` (QEMU sends a serial BREAK), then press `g`. That is SysRq-g.

Commands worth knowing:
```
help          ps          bta           bt <pid>
lsmod         dmesg       ftdump        md <addr>     (dump memory)
rd            (registers) bp <sym>      go            (resume)
```
`ftdump` prints the ftrace buffer from inside KDB, which is handy after a hang.

KDB freezes the whole machine while you're in it. It is for inspecting a stopped kernel, not for running a live one. For live work, use Part B.

You can add your own KDB commands from a module with `kdb_register()`. Check the exact signature in `include/linux/kdb.h` in your tree, because it has changed between versions. Then you can type your own commands at the `kdb>` prompt.

## Part B: do userspace-style tasks from kernel space

Most things userspace does through syscalls have a direct in-kernel equivalent:

| Userspace | Kernel space |
|---|---|
| `socket()`/`connect()`/`send()` | `sock_create_kern()`, `sock_sendmsg()`, `kernel_connect()` |
| `open()`/`read()`/`write()` | `filp_open()`, `kernel_read()`, `kernel_write()` |
| `pthread_create()` | `kthread_run()` |
| `sleep()`, `setitimer()` | `msleep()`, `hrtimer`, workqueues |
| `fork`+`exec` | `call_usermodehelper()` (this one still starts a userspace process) |
| printf to terminal | `pr_info()` (goes to the serial console) |

Here is a small module that sends a UDP message from a kernel thread. No process is involved. APIs shift between versions, so if it fails to compile, `grep` the function in your tree's headers and adapt:

```c
// ~/netlab/kmods/kudp/kudp.c
#include <linux/module.h>
#include <linux/kthread.h>
#include <linux/delay.h>
#include <linux/uio.h>
#include <linux/net.h>
#include <linux/in.h>
#include <net/net_namespace.h>

static struct socket *sock;
static struct task_struct *thr;

static int worker(void *unused)
{
	struct sockaddr_in addr = {
		.sin_family = AF_INET,
		.sin_port = htons(9999),
		.sin_addr.s_addr = htonl(0x0a000202),	/* 10.0.2.2 = host */
	};
	int n = 0;

	while (!kthread_should_stop()) {
		char buf[64];
		struct kvec vec = { .iov_base = buf };
		struct msghdr msg = { .msg_name = &addr, .msg_namelen = sizeof(addr) };
		int ret;

		vec.iov_len = scnprintf(buf, sizeof(buf), "hello from kernel #%d\n", n++);
		iov_iter_kvec(&msg.msg_iter, ITER_SOURCE, &vec, 1, vec.iov_len);
		ret = sock_sendmsg(sock, &msg);
		pr_info("kudp: sent #%d ret=%d\n", n, ret);
		msleep_interruptible(2000);
	}
	return 0;
}

static int __init kudp_init(void)
{
	int ret = sock_create_kern(&init_net, AF_INET, SOCK_DGRAM, IPPROTO_UDP, &sock);

	if (ret)
		return ret;
	thr = kthread_run(worker, NULL, "kudp");
	if (IS_ERR(thr)) {
		sock_release(sock);
		return PTR_ERR(thr);
	}
	return 0;
}

static void __exit kudp_exit(void)
{
	kthread_stop(thr);
	sock_release(sock);
}

module_init(kudp_init);
module_exit(kudp_exit);
MODULE_LICENSE("GPL");
```

Build it out of tree against your kernel:
```bash
cd ~/netlab/kmods/kudp
echo 'obj-m += kudp.o' > Makefile
make -C ~/Documents/linux-7.3.5 M=$PWD LLVM=1 modules
```

Share the folder with the guest by adding this line to `run-full.sh`:
```bash
  -virtfs local,path=$HOME/netlab/kmods,mount_tag=kmods,security_model=none \
```

Then run:
```bash
# on the VMware VM, to receive
nc -ulp 9999

# in the guest
mkdir -p /kmods && mount -t 9p -o trans=virtio kmods /kmods
insmod /kmods/kudp/kudp.ko        # kernel thread starts sending
rmmod kudp
```
You'll see `hello from kernel #N` appear in the host terminal, and the `kudp: sent` lines on the serial console. Trace it with the tools you already have: `bpftrace -e 'kprobe:udp_sendmsg { printf("%s\n", comm); }'` will show comm as `kudp`, a kernel thread.

Good exercises after this are a kernel TCP client (`kernel_connect`), reading `/proc/version` with `kernel_read`, and a workqueue or `hrtimer` instead of `msleep`. In-tree examples of kernel-initiated networking are NFS (`net/sunrpc`) and `drivers/target/iscsi`.

## Part C: boot with essentially no userspace

The kernel won't boot without an init process, but init can do nothing. Make a minimal initramfs:
```bash
mkdir -p ~/netlab/min && cd ~/netlab/min
printf '#include <unistd.h>\nint main(void){for(;;)pause();}\n' > init.c
gcc -static -O2 -o init init.c
echo init | cpio -H newc -o --quiet | gzip > ../min.cpio.gz
```
Boot with `-initrd ~/netlab/min.cpio.gz` and no `root=`. The system then does nothing but run the kernel, and everything happens through KDB, sysrq or code compiled into the kernel. If you build your code as built-in (`=y`), it runs at boot from `module_init` with no `insmod`.

## Notes

- **Kernel code has no libc, no floats, and tight stack limits** (a few KB). A bug can crash the machine, and you can't catch it. This is why we use the disposable guest.
- **Rust:** the in-kernel Rust abstractions for sockets and kthreads are limited at this point. Check `rust/kernel/` in your tree for what exists. For these exercises C is the practical choice. Rust fits well for the misc device and debugfs samples, such as `samples/rust/rust_misc_device.rs`.

I'd start with Part B, since it works with your current setup and doesn't change the kernel config. Do you want a second exercise that receives data in the kernel (a kernel UDP listener), so you have both directions working?

"Hooks" covers several different mechanisms. They all let you attach your code to a point in the kernel, but they differ in who can attach, what you can change, and how you register.

## The map

| Mechanism | Where it lives | Can it change behavior? | Typical use |
|---|---|---|---|
| **Netfilter hooks** | 5 points in the IP path (`PREROUTING`, `INPUT`, `FORWARD`, `OUTPUT`, `POSTROUTING`) | Yes: accept, drop, modify, steal | Firewalls, NAT, packet logging |
| **LSM hooks** | ~200 `security_*()` calls (`security/security.c`, `include/linux/lsm_hook_defs.h`) | Yes: allow or deny | SELinux, AppArmor, Landlock, BPF LSM |
| **kprobes / fprobe / ftrace** | Almost any function | Observe, or alter registers | Dynamic debugging, tracing |
| **Tracepoints** | Static, ~1500 points placed by developers (`events/`) | Observe only | Stable tracing interface |
| **eBPF** (XDP, TC, fentry, LSM-BPF) | Attaches to most of the above | Depends on the type | Safe programmable hooks |
| **Notifier chains** | `register_netdevice_notifier()`, `register_die_notifier()` etc. | Yes, via return codes | Reacting to device, panic or CPU events |
| **Protocol handlers** | `dev_add_pack()`, `inet_add_protocol()` | Observe or consume | Custom ethertypes, sniffers |
| **seccomp / audit** | Syscall entry | Allow, deny or log syscalls | Sandboxing |

Static hooks (tracepoints, Netfilter, LSM) are stable interfaces that maintainers accept. Dynamic ones (kprobes) work on any function but break when a function is renamed or inlined.

## Hands-on 1: a Netfilter hook (you can change packet fate)

Create `~/netlab/kmods/nfhook/nfhook.c`:

```c
#include <linux/module.h>
#include <linux/netfilter.h>
#include <linux/netfilter_ipv4.h>
#include <linux/ip.h>
#include <linux/tcp.h>
#include <net/net_namespace.h>

static unsigned int nf_fn(void *priv, struct sk_buff *skb,
			  const struct nf_hook_state *state)
{
	struct iphdr *iph = ip_hdr(skb);
	struct tcphdr *th;

	if (iph->protocol != IPPROTO_TCP)
		return NF_ACCEPT;
	if (!pskb_may_pull(skb, iph->ihl * 4 + sizeof(*th)))
		return NF_ACCEPT;
	th = (struct tcphdr *)((u8 *)iph + iph->ihl * 4);

	if (th->syn && !th->ack)
		pr_info("nfhook: SYN %pI4:%u -> %pI4:%u dev=%s\n",
			&iph->saddr, ntohs(th->source),
			&iph->daddr, ntohs(th->dest), state->in->name);

	if (ntohs(th->dest) == 9999)	/* drop everything to port 9999 */
		return NF_DROP;
	return NF_ACCEPT;
}

static struct nf_hook_ops ops = {
	.hook = nf_fn,
	.pf = NFPROTO_IPV4,
	.hooknum = NF_INET_PRE_ROUTING,
	.priority = NF_IP_PRI_FIRST,
};

static int __init m_init(void) { return nf_register_net_hook(&init_net, &ops); }
static void __exit m_exit(void) { nf_unregister_net_hook(&init_net, &ops); }
module_init(m_init);
module_exit(m_exit);
MODULE_LICENSE("GPL");
```

Build and test:

```bash
cd ~/netlab/kmods/nfhook
echo 'obj-m += nfhook.o' > Makefile
make -C ~/Documents/linux-7.3.5 M=$PWD LLVM=1 modules

# in the guest (with the /kmods 9p share mounted)
insmod /kmods/nfhook/nfhook.ko
nc -l 9000 & nc 127.0.0.1 9000       # SYN is logged, connection works
nc -l 9999 & nc -w2 127.0.0.1 9999   # SYN is logged, then dropped
rmmod nfhook
```

Things to notice:
- Returning `NF_DROP` makes the kernel free the skb for you. Don't free it yourself.
- Return values are `NF_ACCEPT`, `NF_DROP`, `NF_STOLEN` (you now own the skb), `NF_QUEUE` and `NF_REPEAT`.
- Priority orders your hook against conntrack, iptables and nftables. Constants live in `include/uapi/linux/netfilter_ipv4.h`.
- Read how the core calls hooks in `net/netfilter/core.c`, and see the traffic in `/proc/net/netfilter/` and `nft list ruleset`.

## Hands-on 2: a kprobe (observe any function)

```c
// ~/netlab/kmods/kp/kp.c
#include <linux/module.h>
#include <linux/kprobes.h>

static int pre(struct kprobe *p, struct pt_regs *regs)
{
	/* x86-64: rdi=arg0 (sk), rsi=arg1 (msg), rdx=arg2 (size) */
	pr_info_ratelimited("kp: %s tcp_sendmsg size=%lu\n", current->comm, regs->dx);
	return 0;
}

static struct kprobe kp = { .symbol_name = "tcp_sendmsg", .pre_handler = pre };

static int __init m_init(void) { return register_kprobe(&kp); }
static void __exit m_exit(void) { unregister_kprobe(&kp); }
module_init(m_init);
module_exit(m_exit);
MODULE_LICENSE("GPL");
```

Same build recipe. Run `curl` or `nc` in the guest and watch the serial console. Caveats:
- `kallsyms_lookup_name()` is no longer exported to modules, so `register_kprobe` with `symbol_name` is the supported way to hook an arbitrary function.
- It fails with `-EINVAL` or `-ENOENT` if the function is inlined, renamed, or on the blacklist (`/sys/kernel/debug/kprobes/blacklist`). Check the name with `grep -w tcp_sendmsg /proc/kallsyms`.
- A handler runs in atomic context. Don't sleep, and keep it short. Use `trace_printk` or ratelimited printing for hot functions.
- Newer kernels also have `fprobe` (function entry/exit, fast, used by BPF fentry). It's the better choice for tracing whole functions.

## Hands-on 3: eBPF as a safe hook (no module, no crash risk)

For observation, no kernel code is needed:
```bash
bpftrace -e 'fentry:tcp_sendmsg { printf("%s size=%d\n", comm, args.size); }'
bpftrace -e 'tracepoint:tcp:tcp_retransmit_skb { printf("retransmit %s\n", comm); }'
```
For hooks that change behavior, use XDP/TC (packet decisions) or BPF LSM (allow/deny). Your config already supports BPF LSM, with `bpf` in the `LSM` string. Writing those programs needs libbpf and `bpftool`, which I'd cover as its own step.

## Finding the right hook

```bash
# in the kernel tree
grep -rn "NF_INET_PRE_ROUTING" net/ipv4/ | head          # where Netfilter hooks are called
less include/linux/lsm_hook_defs.h                        # every LSM hook and its arguments
grep -rn "security_file_open" fs/ security/ | head        # where a hook fires and who implements it
ls /sys/kernel/tracing/events/                            # all static tracepoints in the guest
```

## Choosing a mechanism

- **Just watching, nothing to change:** tracepoint first, then fentry/kprobe, via bpftrace.
- **Need to drop, modify or redirect packets:** Netfilter (kernel module), or XDP/TC (BPF).
- **Need to allow or deny an action (file open, exec, socket create):** an LSM hook, either a real LSM or BPF LSM.
- **Reacting to system events (a link going up, a panic):** a notifier chain.
- **You're writing a patch for upstream:** use existing static hooks and add a tracepoint if needed. Don't add kprobes to shipped code.

## Safety rules for hook code

- Hooks run in softirq or atomic context. No sleeping, no `GFP_KERNEL` allocations (use `GFP_ATOMIC`), and no blocking locks.
- Always unregister in the exit function, or the next event jumps into freed memory.
- Check lengths with `pskb_may_pull()` before reading headers. The packet can be shorter than its header claims, and a bug here is a security hole.
- Test with KASAN and lockdep on (the sanitizer build) before trusting the code.

Which would you like to take further: a Netfilter module that modifies packets (NAT-style), an LSM-BPF program, or the LSM hook flow in the C source (e.g. tracing `security_file_open` from the syscall down to Landlock)?