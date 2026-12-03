ARCH := $(shell uname -m)
all: afpacket xdp_user ../bpf/xdp_count.bpf.o

afpacket: afpacket.c
	gcc -O2 -Wall -o $@ $<

xdp_user: xdp_user.c
	gcc -O2 -Wall -o $@ $< -lbpf

../bpf/xdp_count.bpf.o: ../bpf/xdp_count.bpf.c
	clang -O2 -g -target bpf -I/usr/include/$(ARCH)-linux-gnu -c $< -o $@

clean:
	rm -f afpacket xdp_user ../bpf/xdp_count.bpf.o
