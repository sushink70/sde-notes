// Go (cilium/ebpf) loader for ../../bpf/xdp_count.bpf.o
// Build: go build -o xdp ./xdp   Run: sudo ./xdp <iface> [path/to/xdp_count.bpf.o]
package main

import (
	"fmt"
	"log"
	"net"
	"os"
	"os/signal"
	"syscall"
	"time"

	"github.com/cilium/ebpf"
	"github.com/cilium/ebpf/link"
	"github.com/cilium/ebpf/rlimit"
)

type statVal struct{ Pkts, Bytes uint64 }

func main() {
	if len(os.Args) < 2 {
		log.Fatalf("usage: %s <iface> [obj]", os.Args[0])
	}
	objPath := "../bpf/xdp_count.bpf.o"
	if len(os.Args) > 2 {
		objPath = os.Args[2]
	}
	ifc, err := net.InterfaceByName(os.Args[1])
	if err != nil {
		log.Fatal(err)
	}
	if err := rlimit.RemoveMemlock(); err != nil {
		log.Fatal(err)
	}

	spec, err := ebpf.LoadCollectionSpec(objPath)
	if err != nil {
		log.Fatalf("load spec: %v", err)
	}
	var objs struct {
		Prog      *ebpf.Program `ebpf:"xdp_count"`
		SrcStats  *ebpf.Map     `ebpf:"src_stats"`
		ProtoPkts *ebpf.Map     `ebpf:"proto_pkts"`
	}
	if err := spec.LoadAndAssign(&objs, nil); err != nil {
		log.Fatalf("load objects: %v", err)
	}
	defer objs.Prog.Close()
	defer objs.SrcStats.Close()
	defer objs.ProtoPkts.Close()

	l, err := link.AttachXDP(link.XDPOptions{
		Program:   objs.Prog,
		Interface: ifc.Index,
		Flags:     link.XDPGenericMode, // works on VMware virtual NICs
	})
	if err != nil {
		log.Fatalf("attach: %v", err)
	}
	defer l.Close() // detaches XDP on exit
	fmt.Println("XDP attached to", ifc.Name, "- Ctrl-C to detach")

	sig := make(chan os.Signal, 1)
	signal.Notify(sig, os.Interrupt, syscall.SIGTERM)
	tick := time.NewTicker(2 * time.Second)
	defer tick.Stop()

	for {
		select {
		case <-sig:
			fmt.Println("\ndetaching")
			return
		case <-tick.C:
			var tcp, udp, icmp uint64
			for k, p := range map[uint32]*uint64{6: &tcp, 17: &udp, 1: &icmp} {
				_ = objs.ProtoPkts.Lookup(k, p)
			}
			fmt.Printf("\nTCP=%d UDP=%d ICMP=%d\n", tcp, udp, icmp)

			var key uint32
			var val statVal
			it := objs.SrcStats.Iterate()
			for it.Next(&key, &val) {
				// key holds the address in network byte order, read as native u32
				ip := net.IPv4(byte(key), byte(key>>8), byte(key>>16), byte(key>>24))
				fmt.Printf("  %-15s %8d pkts %10d bytes\n", ip, val.Pkts, val.Bytes)
			}
		}
	}
}
