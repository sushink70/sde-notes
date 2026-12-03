// C (libbpf) loader for bpf/xdp_count.bpf.o
// Build: see Makefile.   Run: sudo ./xdp_user <iface> [path/to/xdp_count.bpf.o]
#include <arpa/inet.h>
#include <bpf/bpf.h>
#include <bpf/libbpf.h>
#include <linux/if_link.h>
#include <net/if.h>
#include <signal.h>
#include <stdio.h>
#include <unistd.h>

struct stat_val { __u64 pkts, bytes; };
static volatile sig_atomic_t stop;
static void on_sig(int s) { (void)s; stop = 1; }

int main(int argc, char **argv)
{
	if (argc < 2) { fprintf(stderr, "usage: %s <iface> [obj]\n", argv[0]); return 1; }
	const char *obj_path = argc > 2 ? argv[2] : "../bpf/xdp_count.bpf.o";
	int ifindex = if_nametoindex(argv[1]);
	if (!ifindex) { perror("if_nametoindex"); return 1; }

	struct bpf_object *obj = bpf_object__open_file(obj_path, NULL);
	if (!obj || bpf_object__load(obj)) { fprintf(stderr, "load %s failed\n", obj_path); return 1; }

	struct bpf_program *prog = bpf_object__find_program_by_name(obj, "xdp_count");
	struct bpf_map *src_map = bpf_object__find_map_by_name(obj, "src_stats");
	struct bpf_map *proto_map = bpf_object__find_map_by_name(obj, "proto_pkts");
	if (!prog || !src_map || !proto_map) { fprintf(stderr, "missing prog/map\n"); return 1; }

	int pfd = bpf_program__fd(prog);
	if (bpf_xdp_attach(ifindex, pfd, XDP_FLAGS_SKB_MODE, NULL)) {  // generic mode: works in VMs
		perror("bpf_xdp_attach"); return 1;
	}
	signal(SIGINT, on_sig);
	signal(SIGTERM, on_sig);
	printf("XDP attached to %s. Ctrl-C to detach.\n", argv[1]);

	int sfd = bpf_map__fd(src_map), qfd = bpf_map__fd(proto_map);
	while (!stop) {
		sleep(2);
		__u32 k_tcp = 6, k_udp = 17, k_icmp = 1;
		__u64 tcp = 0, udp = 0, icmp = 0;
		bpf_map_lookup_elem(qfd, &k_tcp, &tcp);
		bpf_map_lookup_elem(qfd, &k_udp, &udp);
		bpf_map_lookup_elem(qfd, &k_icmp, &icmp);
		printf("\nTCP=%llu UDP=%llu ICMP=%llu\n", tcp, udp, icmp);

		__u32 key, next, *prev = NULL;
		struct stat_val v;
		while (!bpf_map_get_next_key(sfd, prev, &next)) {
			key = next; prev = &key;
			if (bpf_map_lookup_elem(sfd, &key, &v)) continue;
			char ip[INET_ADDRSTRLEN];
			inet_ntop(AF_INET, &key, ip, sizeof ip);
			printf("  %-15s %8llu pkts %10llu bytes\n", ip, v.pkts, v.bytes);
		}
	}
	bpf_xdp_detach(ifindex, XDP_FLAGS_SKB_MODE, NULL);
	bpf_object__close(obj);
	printf("\ndetached.\n");
	return 0;
}
