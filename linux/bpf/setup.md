Your setup sounds like a good place to learn: **build and boot your kernel in QEMU, then run the eBPF tools and programs inside the guest**. I couldn’t retrieve the setup notes link from here, so I can’t tailor this to its exact commands yet. The steps below assume a Debian or Ubuntu style guest; package names may differ on your distro.

## Start with this mental model

For this first exercise, you don’t need to modify kernel networking code. You’ll load a small eBPF program from **guest userspace** into the **kernel you booted in QEMU** and attach it to a virtual network interface. Then you’ll send test traffic and read the program’s packet counts.

A network namespace gives you an isolated set of networking interfaces and routes. A **veth pair** connects two namespaces like a virtual cable, so the test traffic stays in your guest and does not use your normal network interface.

## 1. Check your QEMU guest kernel

Inside the guest, run:

```sh
uname -a
grep -E 'CONFIG_(BPF|BPF_SYSCALL|BPF_JIT|BPF_JIT_ALWAYS_ON|DEBUG_INFO_BTF|NET_CLS_BPF|NET_ACT_BPF|XDP_SOCKETS)=' \
  /boot/config-$(uname -r) 2>/dev/null || zcat /proc/config.gz | \
  grep -E 'CONFIG_(BPF|BPF_SYSCALL|BPF_JIT|BPF_JIT_ALWAYS_ON|DEBUG_INFO_BTF|NET_CLS_BPF|NET_ACT_BPF)='
```

For the initial lab, look for at least:

```text
CONFIG_BPF=y
CONFIG_BPF_SYSCALL=y
CONFIG_NET_CLS_BPF=y
CONFIG_NET_ACT_BPF=y
```

Also check whether kernel BTF is available:

```sh
ls -l /sys/kernel/btf/vmlinux
```

BTF is useful for modern CO-RE eBPF projects, but a missing BTF file does not necessarily prevent every basic eBPF lab. The kernel’s [BTF documentation](https://docs.kernel.org/bpf/btf.html) explains what it provides.

## 2. Install guest-side tools

In a Debian or Ubuntu guest, try:

```sh
sudo apt update
sudo apt install clang llvm libbpf-dev bpftool iproute2 iputils-ping tcpdump
```

You’ll use `clang` to compile the eBPF program, `ip` to build the namespace lab, and `bpftool` to inspect what the kernel loaded. Package availability can vary with the guest’s distro and release.

## 3. Make an isolated two-namespace network

Run these commands inside the guest:

```sh
sudo ip netns add left
sudo ip netns add right

sudo ip link add veth-left type veth peer name veth-right
sudo ip link set veth-left netns left
sudo ip link set veth-right netns right

sudo ip -n left addr add 10.0.0.1/24 dev veth-left
sudo ip -n right addr add 10.0.0.2/24 dev veth-right

sudo ip -n left link set lo up
sudo ip -n right link set lo up
sudo ip -n left link set veth-left up
sudo ip -n right link set veth-right up
```

Check that the two sides can reach one another:

```sh
sudo ip netns exec left ping -c 3 10.0.0.2
```

You’ve now created an isolated virtual link for experiments. `left` and `right` each have their own network view, and the veth pair is the cable between them.

## 4. First eBPF project: count packets with TC

Start with **TC eBPF** because it attaches to an interface in the regular `skb` packet path and works well with veth interfaces. The first program should only count packets; don’t make it drop or redirect traffic yet.

The learning steps are:

1. Write a small `SEC("tc")` program that receives a `struct __sk_buff *`.
2. Add a BPF map to hold a packet counter.
3. Compile it with Clang for the BPF target.
4. Attach it to `veth-left` ingress using `tc`.
5. Ping from `left` to `right`.
6. Read the map and compare its count with `tcpdump`.

For a first pass, use the kernel’s [BPF documentation](https://docs.kernel.org/bpf/) and the examples installed with libbpf or available in the kernel source. Once the counter works, extend it to distinguish IPv4 from IPv6, then TCP from UDP.

## 5. A sensible learning order

After the TC counter, I’d go in this order:

1. **TC packet counter:** maps, packet context, attaching and detaching.
2. **Packet parsing:** Ethernet, IPv4/IPv6, TCP/UDP, with bounds checks the verifier can follow.
3. **Tracing:** use a networking tracepoint or `fentry`/`fexit` program to observe kernel behavior.
4. **XDP:** compare its earlier packet-processing point with TC. QEMU’s virtual NIC and the selected driver affect whether native XDP is available; generic XDP is another mode.
5. **Only then, filtering or redirecting:** first test inside the namespaces so a mistake can’t cut off your access.

The key distinction is that **network namespaces are the isolated test network**, while **eBPF is the program you attach to a kernel hook in that network path**.

If you paste the relevant parts of your setup notes—especially the QEMU launch command, guest distro, kernel version, and how you provide the guest root filesystem—I can adapt the commands and help write the first counter program for your exact setup.