// AF_PACKET monitor in C: per-protocol and per-source-IP counters.
// Build: gcc -O2 -Wall -o afpacket afpacket.c   Run: sudo ./afpacket [iface]
#include <arpa/inet.h>
#include <net/if.h>
#include <linux/if_packet.h>
#include <linux/if_ether.h>
#include <netinet/ip.h>
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>

#define MAX_SRC 256
struct src { uint32_t ip; unsigned long pkts, bytes; };
static struct src srcs[MAX_SRC];
static int nsrc;
static unsigned long proto_cnt[256];

static void account(uint32_t ip, unsigned len)
{
	for (int i = 0; i < nsrc; i++)
		if (srcs[i].ip == ip) { srcs[i].pkts++; srcs[i].bytes += len; return; }
	if (nsrc < MAX_SRC)
		srcs[nsrc++] = (struct src){ ip, 1, len };
}

static void report(void)
{
	printf("\nTCP=%lu UDP=%lu ICMP=%lu\n", proto_cnt[6], proto_cnt[17], proto_cnt[1]);
	for (int i = 0; i < nsrc; i++) {
		char b[INET_ADDRSTRLEN];
		inet_ntop(AF_INET, &srcs[i].ip, b, sizeof b);
		printf("  %-15s %8lu pkts %10lu bytes\n", b, srcs[i].pkts, srcs[i].bytes);
	}
	fflush(stdout);
}

int main(int argc, char **argv)
{
	int fd = socket(AF_PACKET, SOCK_RAW, htons(ETH_P_ALL));
	if (fd < 0) { perror("socket (need root)"); return 1; }

	if (argc > 1) {                                  // bind to one interface
		struct sockaddr_ll sll = { .sll_family = AF_PACKET,
			.sll_protocol = htons(ETH_P_ALL),
			.sll_ifindex = if_nametoindex(argv[1]) };
		if (!sll.sll_ifindex || bind(fd, (void *)&sll, sizeof sll) < 0) {
			perror("bind"); return 1;
		}
	}

	unsigned char buf[65536];
	struct pollfd p = { .fd = fd, .events = POLLIN };
	for (;;) {
		int r = poll(&p, 1, 2000);
		if (r == 0) { report(); continue; }
		ssize_t n = recv(fd, buf, sizeof buf, 0);
		if (n < (ssize_t)(sizeof(struct ethhdr) + sizeof(struct iphdr))) continue;
		struct ethhdr *eth = (void *)buf;
		if (ntohs(eth->h_proto) != ETH_P_IP) continue;
		struct iphdr *ip = (void *)(eth + 1);
		proto_cnt[ip->protocol]++;
		account(ip->saddr, (unsigned)n);
	}
}
