# Hooking a packet monitor into the Linux networking stack

You can attach to the stack at four main layers. They differ in how early they see the packet and how much they cost.

| Layer | Mechanism | Sees | Typical use |
|---|---|---|---|
| NIC driver | **XDP** (eBPF) | Raw frame, before an `sk_buff` exists | DDoS filtering, fast counters |
| Traffic control | **tc / cls_bpf** (eBPF) | Frames on ingress and egress | Shaping, per-flow stats |
| IP layer | **Netfilter hooks** (kernel module or eBPF) | IP packets at PRE_ROUTING, LOCAL_IN, FORWARD, LOCAL_OUT, POST_ROUTING | Firewalls, NAT, monitors |
| Socket layer | `AF_PACKET` (libpcap, tcpdump) | A copy of the packet in user space | Sniffers, Wireshark |

"Hooking" in the strict sense means registering a callback with **Netfilter**. That is what this project does.

## Project: `netmon`, a kernel packet monitor

It's a small Netfilter kernel module. It counts packets and bytes per protocol and per source IP, and logs new TCP connection attempts (SYN packets). The results are readable at `/proc/netmon`.

### 1. VMware and Ubuntu setup

- Use an Ubuntu 22.04 or 24.04 VM with the network adapter in **NAT** or **Bridged** mode.
- Disable Secure Boot, or the unsigned module won't load. Power off the VM, then go to VM Settings → Options → Advanced → untick *Enable secure boot*. Alternatively, sign the module with MOK.
- Install the build tools:

```bash
sudo apt update
sudo apt install -y build-essential linux-headers-$(uname -r)
```

### 2. `netmon.c`

```c
// SPDX-License-Identifier: GPL-2.0
#include <linux/module.h>
#include <linux/kernel.h>
#include <linux/netfilter.h>
#include <linux/netfilter_ipv4.h>
#include <linux/ip.h>
#include <linux/tcp.h>
#include <linux/skbuff.h>
#include <linux/proc_fs.h>
#include <linux/seq_file.h>
#include <linux/spinlock.h>
#include <net/net_namespace.h>

MODULE_LICENSE("GPL");
MODULE_DESCRIPTION("Netfilter packet monitor demo");

#define MAX_TALKERS 64
enum { P_TCP, P_UDP, P_ICMP, P_OTHER, P_MAX };
static const char *pname[P_MAX] = { "TCP", "UDP", "ICMP", "OTHER" };

static atomic64_t pkts[P_MAX], bytes[P_MAX];

struct talker { __be32 ip; u64 pkts; u64 bytes; };
static struct talker talkers[MAX_TALKERS];
static int ntalkers;
static DEFINE_SPINLOCK(tlock);

static void account_talker(__be32 ip, unsigned int len)
{
	int i;

	spin_lock_bh(&tlock);
	for (i = 0; i < ntalkers; i++)
		if (talkers[i].ip == ip)
			goto found;
	if (ntalkers == MAX_TALKERS) {      /* table full: drop new entries */
		spin_unlock_bh(&tlock);
		return;
	}
	i = ntalkers++;
	talkers[i].ip = ip;
found:
	talkers[i].pkts++;
	talkers[i].bytes += len;
	spin_unlock_bh(&tlock);
}

static unsigned int mon_hook(void *priv, struct sk_buff *skb,
			     const struct nf_hook_state *state)
{
	struct iphdr *iph;
	int idx;

	if (!skb || !pskb_may_pull(skb, sizeof(struct iphdr)))
		return NF_ACCEPT;
	iph = ip_hdr(skb);

	switch (iph->protocol) {
	case IPPROTO_TCP:  idx = P_TCP;   break;
	case IPPROTO_UDP:  idx = P_UDP;   break;
	case IPPROTO_ICMP: idx = P_ICMP;  break;
	default:           idx = P_OTHER; break;
	}
	atomic64_inc(&pkts[idx]);
	atomic64_add(skb->len, &bytes[idx]);

	/* Only per-IP stats for inbound traffic */
	if (state->hook == NF_INET_PRE_ROUTING)
		account_talker(iph->saddr, skb->len);

	if (iph->protocol == IPPROTO_TCP &&
	    pskb_may_pull(skb, iph->ihl * 4 + sizeof(struct tcphdr))) {
		struct tcphdr *th;

		iph = ip_hdr(skb);                       /* may have moved */
		th = (struct tcphdr *)((u8 *)iph + iph->ihl * 4);
		if (th->syn && !th->ack)
			pr_info_ratelimited("netmon: SYN %pI4:%u -> %pI4:%u\n",
				&iph->saddr, ntohs(th->source),
				&iph->daddr, ntohs(th->dest));
	}
	return NF_ACCEPT;   /* monitor only: never drop */
}

static struct nf_hook_ops ops[] = {
	{ .hook = mon_hook, .pf = NFPROTO_IPV4,
	  .hooknum = NF_INET_PRE_ROUTING, .priority = NF_IP_PRI_FIRST },
	{ .hook = mon_hook, .pf = NFPROTO_IPV4,
	  .hooknum = NF_INET_LOCAL_OUT,   .priority = NF_IP_PRI_FIRST },
};

static int netmon_show(struct seq_file *m, void *v)
{
	int i;

	seq_puts(m, "PROTO     PACKETS        BYTES\n");
	for (i = 0; i < P_MAX; i++)
		seq_printf(m, "%-6s %10lld %12lld\n", pname[i],
			   atomic64_read(&pkts[i]), atomic64_read(&bytes[i]));

	seq_puts(m, "\nSOURCE IP          PACKETS        BYTES\n");
	spin_lock_bh(&tlock);
	for (i = 0; i < ntalkers; i++)
		seq_printf(m, "%-15pI4 %10llu %12llu\n", &talkers[i].ip,
			   talkers[i].pkts, talkers[i].bytes);
	spin_unlock_bh(&tlock);
	return 0;
}

static int netmon_open(struct inode *inode, struct file *file)
{
	return single_open(file, netmon_show, NULL);
}

static const struct proc_ops netmon_pops = {
	.proc_open    = netmon_open,
	.proc_read    = seq_read,
	.proc_lseek   = seq_lseek,
	.proc_release = single_release,
};

static int __init netmon_init(void)
{
	int ret = nf_register_net_hooks(&init_net, ops, ARRAY_SIZE(ops));

	if (ret)
		return ret;
	if (!proc_create("netmon", 0444, NULL, &netmon_pops)) {
		nf_unregister_net_hooks(&init_net, ops, ARRAY_SIZE(ops));
		return -ENOMEM;
	}
	pr_info("netmon: loaded\n");
	return 0;
}

static void __exit netmon_exit(void)
{
	remove_proc_entry("netmon", NULL);
	nf_unregister_net_hooks(&init_net, ops, ARRAY_SIZE(ops));
	pr_info("netmon: unloaded\n");
}

module_init(netmon_init);
module_exit(netmon_exit);
```

### 3. `Makefile`

The recipe lines must start with a tab.

```make
obj-m += netmon.o
all:
	make -C /lib/modules/$(shell uname -r)/build M=$(PWD) modules
clean:
	make -C /lib/modules/$(shell uname -r)/build M=$(PWD) clean
```

### 4. Build, load and test

```bash
make
sudo insmod netmon.ko
cat /proc/netmon
sudo dmesg -w            # watch SYN logs in a second terminal
```

To generate traffic:

- From the **Windows host**, run `ping <vm-ip>`. Run `ssh user@<vm-ip>` too if you've installed `openssh-server` in the VM. You can also run `curl http://<vm-ip>` after `sudo apt install nginx`.
- Inside the VM, run `curl https://example.com` and `ping 8.8.8.8` to see outbound traffic and replies.
- Find the VM's IP with `ip a`.

Each ping increments the ICMP counters, and each new connection logs a SYN line. To unload the module, run `sudo rmmod netmon`.

### 5. Extensions

- Add a `NF_DROP` rule, for example blocking a source IP written via `/proc`, to turn the monitor into a mini firewall.
- Add IPv6 by registering a second `nf_hook_ops` with `.pf = NFPROTO_IPV6`.
- Replace the linear-search table with a hash table (`DEFINE_HASHTABLE`) or per-CPU counters, which would scale to real traffic.
- Export stats through netlink or `debugfs`, and write a Python or Grafana front end on the VM.

## The eBPF route

Netfilter modules can crash the kernel if you make a mistake. eBPF programs are verified before they run, which is why modern production tools (Cilium, Katran, Cloudflare's DDoS stack) use it. Try this on the same VM:

```bash
sudo apt install -y bpftrace bpfcc-tools linux-tools-generic
sudo bpftrace -e 'tracepoint:net:netif_receive_skb { @[args->name] = count(); }'
```

For the next step, write an XDP program in C with `libbpf`. It would parse Ethernet, IP and TCP headers and update a `BPF_MAP_TYPE_HASH` keyed by source IP. Then attach it with `ip link set dev ens33 xdp obj prog.o sec xdp`. XDP in a VMware VM usually runs in generic (skb) mode, so it's good for learning but not for benchmarking.

## Pitfalls

- Hook functions run in softirq context. They can't sleep, so avoid `kmalloc(GFP_KERNEL)` and mutexes. Use `spin_lock_bh` as shown.
- Always validate the length with `pskb_may_pull()` before reading headers, because `skb` data may be non-linear.
- Test only on your own VM. A bug in a kernel module means a kernel panic, so take a VMware snapshot first.

I wrote this from memory and haven't compiled it here. Kernel APIs shift between versions, but this targets the Ubuntu 22.04 and 24.04 kernels (5.15 to 6.x). If `make` reports an error on your kernel, paste it and I'll adjust the code.

# The other ways to hook into the Linux networking stack

I use the same VM and the same goal as before: count traffic and see who's talking. Find your interface name first, because it's often `ens33` or `ens160` under VMware.

```bash
ip -br a
```

I haven't compiled or run any of this, so tell me if something fails on your kernel.

## Which mechanism to use

| # | Mechanism | Where it hooks | Can it drop or modify? | Difficulty |
|---|---|---|---|---|
| 1 | AF_PACKET, libpcap, tcpdump | Copy of every packet, in user space | No | Easy |
| 2 | NFQUEUE and NFLOG | Netfilter, verdict or copy in user space | Yes (NFQUEUE) | Easy |
| 3 | Tracepoints and kprobes (bpftrace) | Inside kernel functions | No | Easy |
| 4 | XDP (eBPF) | NIC driver, earliest point | Yes | Medium |
| 5 | tc / cls_bpf (eBPF) | Ingress and egress queueing layer | Yes | Medium |
| 6 | `dev_add_pack` (kernel module) | Protocol handler, like AF_PACKET but in-kernel | Observe only | Medium |
| 7 | Netfilter module (previous answer) | IP hooks | Yes | Medium |
| 8 | AF_XDP, DPDK, PF_RING | Bypass the kernel stack | Yes | Hard |

---

## 1. AF_PACKET sockets, libpcap and tcpdump

This is the oldest and safest approach. The kernel clones each packet to your socket, and tcpdump, Wireshark and Zeek all work this way.

```bash
sudo tcpdump -i ens33 -nn 'tcp[tcpflags] & tcp-syn != 0 and tcp[tcpflags] & tcp-ack == 0'
```

Here is a project: a Python per-source-IP counter on a raw socket (`pktmon.py`).

```python
#!/usr/bin/env python3
import socket, struct, collections, time

ETH_P_ALL = 0x0003
s = socket.socket(socket.AF_PACKET, socket.SOCK_RAW, socket.ntohs(ETH_P_ALL))
names = {1: "ICMP", 6: "TCP", 17: "UDP"}
by_proto = collections.Counter()
by_src = collections.Counter()
last = time.time()

while True:
    frame, _ = s.recvfrom(65535)
    if len(frame) < 34 or struct.unpack("!H", frame[12:14])[0] != 0x0800:
        continue                                  # IPv4 only
    proto = frame[23]
    src = socket.inet_ntoa(frame[26:30])
    by_proto[names.get(proto, str(proto))] += 1
    by_src[src] += 1
    if time.time() - last > 3:
        print(dict(by_proto), by_src.most_common(5))
        last = time.time()
```

Run it with `sudo python3 pktmon.py`. If you want Scapy, `sniff(iface="ens33", prn=lambda p: p.summary())` does the same job with decoding built in.

## 2. NFQUEUE and NFLOG

The kernel's Netfilter hands packets to a user-space program and waits for your verdict. This is how some IDS/IPS tools work, including Suricata in inline mode.

```bash
sudo apt install -y python3-netfilterqueue python3-scapy iptables
sudo iptables -I INPUT -p icmp -j NFQUEUE --queue-num 1 --queue-bypass
```

`--queue-bypass` matters. Without it, all matching traffic is dropped whenever your program isn't running.

```python
#!/usr/bin/env python3
from netfilterqueue import NetfilterQueue
from scapy.all import IP

def cb(pkt):
    ip = IP(pkt.get_payload())
    print(f"{ip.src} -> {ip.dst} proto={ip.proto} len={ip.len}")
    pkt.accept()                       # or pkt.drop() to block it

q = NetfilterQueue()
q.bind(1, cb)
try:
    q.run()
finally:
    q.unbind()
```

Then ping the VM from Windows. Try `pkt.drop()` for packets from one IP and watch the ping fail. Clean up with `sudo iptables -D INPUT -p icmp -j NFQUEUE --queue-num 1 --queue-bypass`.

If you only want to observe, NFLOG is cheaper because it copies packets without a verdict:

```bash
sudo iptables -I INPUT -j NFLOG --nflog-group 5
sudo tcpdump -i nflog:5 -nn
```

The nftables equivalent is `nft add rule inet filter input queue num 1`. This assumes you already have an `inet filter` table.

## 3. Tracepoints and kprobes (bpftrace)

You attach to existing kernel functions or static tracepoints, with no kernel module or packet parsing. This is the fastest way to explore.

```bash
sudo apt install -y bpftrace

# Every new outgoing TCP connection and which process made it
sudo bpftrace -e 'kprobe:tcp_v4_connect { printf("%s (pid %d)\n", comm, pid); }'

# TCP state changes with ports
sudo bpftrace -e 'tracepoint:sock:inet_sock_set_state
  /args->protocol == 6/ { printf("%s %d->%d state %d->%d\n", comm, args->sport, args->dport, args->oldstate, args->newstate); }'

# Where is the kernel dropping packets?
sudo bpftrace -e 'tracepoint:skb:kfree_skb { @[ksym(args->location)] = count(); }'

# Packets received per interface
sudo bpftrace -e 'tracepoint:net:netif_receive_skb { @[args->name] = count(); }'
```

Use `sudo bpftrace -l 'tracepoint:net:*'` and `-l 'kprobe:tcp_*'` to browse what's available. The drop-location one-liner is a good real-world tool for debugging "why is my traffic disappearing" problems.

## 4. XDP (eBPF at the driver)

XDP runs before the kernel allocates an `sk_buff`, so it's the fastest hook. Under VMware it runs in generic mode, which is fine for learning. This is the project: a per-source-IP counter that passes all traffic (`xdp_count.py`).

```bash
sudo apt install -y bpfcc-tools python3-bpfcc linux-headers-$(uname -r)
```

```python
#!/usr/bin/env python3
import sys, time, socket, struct
from bcc import BPF

dev = sys.argv[1]
prog = r"""
#include <uapi/linux/bpf.h>
#include <linux/if_ether.h>
#include <linux/ip.h>

BPF_HASH(stats, u32, u64);

int xdp_count(struct xdp_md *ctx) {
    void *data = (void *)(long)ctx->data;
    void *end  = (void *)(long)ctx->data_end;
    struct ethhdr *eth = data;
    if ((void *)(eth + 1) > end) return XDP_PASS;
    if (eth->h_proto != htons(ETH_P_IP)) return XDP_PASS;
    struct iphdr *ip = (void *)(eth + 1);
    if ((void *)(ip + 1) > end) return XDP_PASS;
    u32 src = ip->saddr;
    stats.increment(src);
    return XDP_PASS;            // XDP_DROP would block it here
}
"""
SKB_MODE = 1 << 1               # generic XDP, works on any NIC
b = BPF(text=prog)
b.attach_xdp(dev, b.load_func("xdp_count", BPF.XDP), SKB_MODE)
print("attached, Ctrl-C to stop")
try:
    while True:
        time.sleep(2)
        for k, v in sorted(b["stats"].items(), key=lambda kv: -kv[1].value)[:10]:
            print(socket.inet_ntoa(struct.pack("I", k.value)), v.value)
        print("---")
except KeyboardInterrupt:
    pass
finally:
    b.remove_xdp(dev, SKB_MODE)
```

Run it with `sudo python3 xdp_count.py ens33`. Change the return to `XDP_DROP` for a chosen IP to build a basic DDoS filter. XDP only sees ingress traffic.

## 5. tc / cls_bpf (eBPF at the queueing layer)

tc works like XDP but runs later, with a full `sk_buff`. It also supports **egress**, which XDP can't do. It's the other half of how Cilium works. This one is a plain C object with no Python loader (`tc_count.c`).

```bash
sudo apt install -y clang llvm libbpf-dev linux-tools-common linux-tools-generic bpftool
```

```c
#include <linux/bpf.h>
#include <linux/if_ether.h>
#include <linux/ip.h>
#include <linux/pkt_cls.h>
#include <bpf/bpf_helpers.h>
#include <bpf/bpf_endian.h>

struct {
    __uint(type, BPF_MAP_TYPE_HASH);
    __uint(max_entries, 256);
    __type(key, __u32);
    __type(value, __u64);
} counts SEC(".maps");

SEC("tc")
int tc_count(struct __sk_buff *skb)
{
    void *data = (void *)(long)skb->data;
    void *end  = (void *)(long)skb->data_end;
    struct ethhdr *eth = data;
    if ((void *)(eth + 1) > end) return TC_ACT_OK;
    if (eth->h_proto != bpf_htons(ETH_P_IP)) return TC_ACT_OK;
    struct iphdr *ip = (void *)(eth + 1);
    if ((void *)(ip + 1) > end) return TC_ACT_OK;

    __u32 proto = ip->protocol;                 /* 1=ICMP 6=TCP 17=UDP */
    __u64 *v = bpf_map_lookup_elem(&counts, &proto);
    if (v) {
        __sync_fetch_and_add(v, 1);
    } else {
        __u64 one = 1;
        bpf_map_update_elem(&counts, &proto, &one, BPF_ANY);
    }
    return TC_ACT_OK;                           /* TC_ACT_SHOT drops */
}

char _license[] SEC("license") = "GPL";
```

```bash
clang -O2 -g -target bpf -I/usr/include/$(uname -m)-linux-gnu -c tc_count.c -o tc_count.o

sudo tc qdisc add dev ens33 clsact
sudo tc filter add dev ens33 ingress bpf da obj tc_count.o sec tc
sudo tc filter add dev ens33 egress  bpf da obj tc_count.o sec tc

sudo bpftool map dump name counts       # read the counters
sudo tc filter show dev ens33 ingress
sudo tc qdisc del dev ens33 clsact      # remove everything
```

## 6. `dev_add_pack`, an in-kernel protocol handler

This is the kernel-side version of AF_PACKET. You register a handler for an EtherType, and the stack delivers a copy of each frame. Use the same Makefile as before, with `obj-m += pktype.o`.

```c
// SPDX-License-Identifier: GPL-2.0
#include <linux/module.h>
#include <linux/netdevice.h>
#include <linux/if_ether.h>
#include <linux/ip.h>
#include <linux/skbuff.h>

MODULE_LICENSE("GPL");

static int pt_rcv(struct sk_buff *skb, struct net_device *dev,
                  struct packet_type *pt, struct net_device *orig)
{
	if (pskb_may_pull(skb, sizeof(struct iphdr))) {
		struct iphdr *iph = ip_hdr(skb);
		pr_info_ratelimited("pktype: %s %pI4 -> %pI4 proto %u len %u\n",
				    dev->name, &iph->saddr, &iph->daddr,
				    iph->protocol, skb->len);
	}
	consume_skb(skb);               /* we own a reference: must free it */
	return NET_RX_SUCCESS;
}

static struct packet_type pt = {
	.type = cpu_to_be16(ETH_P_IP),
	.func = pt_rcv,                 /* .dev = NULL means all interfaces */
};

static int __init m_init(void) { dev_add_pack(&pt); return 0; }
static void __exit m_exit(void) { dev_remove_pack(&pt); }
module_init(m_init);
module_exit(m_exit);
```

Load it with `sudo insmod pktype.ko` and watch with `sudo dmesg -w`. This hook is receive-only and can't drop packets. For per-device interception that can steal packets, look at `netdev_rx_handler_register()`, which bridges, bonding and macvlan use.

## 7. Netfilter module

This is the earlier `netmon.c` answer. Netfilter also has a newer eBPF flavor, `BPF_PROG_TYPE_NETFILTER` (kernel 6.4 and later), which attaches eBPF programs to the same hook points. Ubuntu 24.04's 6.8 kernel has it, but tooling support is still thin.

## 8. Kernel bypass: AF_XDP, DPDK, PF_RING

These skip most of the kernel stack and deliver packets straight into user-space memory for 10 to 100 Gbit rates. **AF_XDP** is the in-kernel option. An XDP program redirects frames into an `XSK` socket, and `libxdp` and the `xdp-tools` package have tutorials. **DPDK** and **PF_RING ZC** take over the NIC entirely. VMware's virtual NICs make performance meaningless, but you can still learn the API with `apt install xdp-tools` or `dpdk` and their sample apps.

---

## Choosing between them

- **Just looking at traffic:** use tcpdump or AF_PACKET (1), or bpftrace (3) for kernel internals.
- **Policy decisions in user space, in Python or Go:** use NFQUEUE (2). It's slow but flexible.
- **Fast filtering or counting at scale:** use XDP (4) for ingress and tc (5) for egress.
- **Learning how the kernel works:** write the modules (6, 7) on a snapshotted VM.

For a portfolio project, the best combination is XDP or tc counters (4, 5) with a Python or Grafana dashboard reading the BPF maps, plus an NFQUEUE or XDP drop rule controlled from the dashboard.

I can build any of these into a complete repo with a README, a dashboard and a test script. Tell me which one.