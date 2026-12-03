// SPDX-License-Identifier: GPL-2.0
// Shared kernel-side eBPF program: counts IPv4 packets/bytes per source IP and per protocol.
// Loaded by the C (libbpf), Go (cilium/ebpf) and Rust (aya) user-space loaders.
#include <linux/bpf.h>
#include <linux/if_ether.h>
#include <linux/ip.h>
#include <bpf/bpf_helpers.h>
#include <bpf/bpf_endian.h>

struct stat_val {
	__u64 pkts;
	__u64 bytes;
};

struct {
	__uint(type, BPF_MAP_TYPE_LRU_HASH);   // old entries evicted automatically
	__uint(max_entries, 4096);
	__type(key, __u32);                    // IPv4 source address (network byte order)
	__type(value, struct stat_val);
} src_stats SEC(".maps");

struct {
	__uint(type, BPF_MAP_TYPE_ARRAY);
	__uint(max_entries, 256);
	__type(key, __u32);                    // IP protocol number
	__type(value, __u64);
} proto_pkts SEC(".maps");

SEC("xdp")
int xdp_count(struct xdp_md *ctx)
{
	void *data = (void *)(long)ctx->data;
	void *end  = (void *)(long)ctx->data_end;

	struct ethhdr *eth = data;
	if ((void *)(eth + 1) > end)
		return XDP_PASS;
	if (eth->h_proto != bpf_htons(ETH_P_IP))
		return XDP_PASS;

	struct iphdr *ip = (void *)(eth + 1);
	if ((void *)(ip + 1) > end)
		return XDP_PASS;

	__u32 proto = ip->protocol;
	__u64 *pc = bpf_map_lookup_elem(&proto_pkts, &proto);
	if (pc)
		__sync_fetch_and_add(pc, 1);

	__u32 src = ip->saddr;
	__u64 len = (__u64)((long)end - (long)data);
	struct stat_val *v = bpf_map_lookup_elem(&src_stats, &src);
	if (v) {
		__sync_fetch_and_add(&v->pkts, 1);
		__sync_fetch_and_add(&v->bytes, len);
	} else {
		struct stat_val init = { .pkts = 1, .bytes = len };
		bpf_map_update_elem(&src_stats, &src, &init, BPF_NOEXIST);
	}
	return XDP_PASS;                       // monitor only; return XDP_DROP to block
}

char LICENSE[] SEC("license") = "GPL";
