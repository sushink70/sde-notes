// AF_PACKET monitor in Go (standard library only).
// Build: go build -o afpacket ./afpacket   Run: sudo ./afpacket [iface]
package main

import (
	"fmt"
	"net"
	"os"
	"sort"
	"sync"
	"syscall"
	"time"
)

const ethPAll = 0x0003

func htons(v uint16) uint16 { return v<<8 | v>>8 }

type stat struct{ pkts, bytes uint64 }

func main() {
	fd, err := syscall.Socket(syscall.AF_PACKET, syscall.SOCK_RAW, int(htons(ethPAll)))
	if err != nil {
		fmt.Fprintln(os.Stderr, "socket (need root):", err)
		os.Exit(1)
	}
	defer syscall.Close(fd)

	if len(os.Args) > 1 {
		ifc, err := net.InterfaceByName(os.Args[1])
		if err != nil {
			fmt.Fprintln(os.Stderr, err)
			os.Exit(1)
		}
		sll := &syscall.SockaddrLinklayer{Protocol: htons(ethPAll), Ifindex: ifc.Index}
		if err := syscall.Bind(fd, sll); err != nil {
			fmt.Fprintln(os.Stderr, "bind:", err)
			os.Exit(1)
		}
	}

	var mu sync.Mutex
	proto := map[byte]uint64{}
	bySrc := map[string]*stat{}

	go func() {
		for range time.Tick(2 * time.Second) {
			mu.Lock()
			fmt.Printf("\nTCP=%d UDP=%d ICMP=%d\n", proto[6], proto[17], proto[1])
			keys := make([]string, 0, len(bySrc))
			for k := range bySrc {
				keys = append(keys, k)
			}
			sort.Slice(keys, func(i, j int) bool { return bySrc[keys[i]].bytes > bySrc[keys[j]].bytes })
			for _, k := range keys {
				fmt.Printf("  %-15s %8d pkts %10d bytes\n", k, bySrc[k].pkts, bySrc[k].bytes)
			}
			mu.Unlock()
		}
	}()

	buf := make([]byte, 65536)
	for {
		n, _, err := syscall.Recvfrom(fd, buf, 0)
		if err != nil {
			continue
		}
		// 14-byte Ethernet header + at least 20-byte IPv4 header
		if n < 34 || buf[12] != 0x08 || buf[13] != 0x00 {
			continue
		}
		src := net.IP(buf[26:30]).String()
		mu.Lock()
		proto[buf[23]]++
		s := bySrc[src]
		if s == nil {
			s = &stat{}
			bySrc[src] = s
		}
		s.pkts++
		s.bytes += uint64(n)
		mu.Unlock()
	}
}
