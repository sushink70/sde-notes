# netmon-lab: packet monitoring on Linux in C, Go and Rust

Run all of this inside your Ubuntu 22.04/24.04 VM (VMware), as root.
Find your interface name with `ip -br a` (often ens33 or ens160).

| Mechanism | C | Go | Rust |
|---|---|---|---|
| AF_PACKET raw socket | c/afpacket.c | go/afpacket | rust/afpacket |
| XDP (eBPF) loader | c/xdp_user.c | go/xdp | rust/xdp |
| eBPF kernel program (shared) | bpf/xdp_count.bpf.c | same file | same file |

The XDP kernel program is always written in restricted C, even when the
loader is Go or Rust. It counts IPv4 packets per source IP and per protocol.

## Setup
    sudo apt update
    sudo apt install -y build-essential clang llvm libbpf-dev golang-go
    curl https://sh.rustup.rs -sSf | sh      # for the Rust parts

## Build and run
    # C
    cd c && make
    sudo ./afpacket ens33
    sudo ./xdp_user ens33 ../bpf/xdp_count.bpf.o

    # Go (needs internet once for go mod tidy)
    cd go && go mod tidy
    go build -o afpacket_bin ./afpacket && sudo ./afpacket_bin ens33
    (cd ../c && make ../bpf/xdp_count.bpf.o)
    go build -o xdp_bin ./xdp && sudo ./xdp_bin ens33 ../bpf/xdp_count.bpf.o

    # Rust
    (cd ../c && make ../bpf/xdp_count.bpf.o)
    cd rust/afpacket && cargo build --release && sudo ./target/release/afpacket ens33
    cd ../xdp && cargo build --release && sudo ./target/release/xdp ens33 ../../bpf/xdp_count.bpf.o

## Generate traffic
From Windows: `ping <vm-ip>`, `curl http://<vm-ip>`. In the VM: `curl https://example.com`.

## Test status
- C afpacket, C xdp_user, Go afpacket, Rust afpacket, Rust xdp: compiled and run, counted loopback traffic correctly.
- go/xdp: NOT compiled (the build sandbox could not download cilium/ebpf). Written against
  cilium/ebpf v0.17; if the build complains, fix is usually a small API rename.
- XDP only sees ingress traffic. AF_PACKET sees both directions (so loopback counts twice).
- Check what is attached: `ip link show ens33` (look for xdpgeneric). Remove: `sudo ip link set ens33 xdpgeneric off`.
