// AF_PACKET monitor in Rust (libc only).
// Build: cargo build --release   Run: sudo ./target/release/afpacket [iface]
use std::collections::HashMap;
use std::ffi::CString;
use std::io;
use std::mem;
use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

const ETH_P_ALL: u16 = 0x0003;

fn main() -> io::Result<()> {
    unsafe {
        let fd = libc::socket(
            libc::AF_PACKET,
            libc::SOCK_RAW,
            (ETH_P_ALL.to_be()) as libc::c_int,
        );
        if fd < 0 {
            eprintln!("socket (need root): {}", io::Error::last_os_error());
            std::process::exit(1);
        }

        if let Some(name) = std::env::args().nth(1) {
            let cname = CString::new(name).unwrap();
            let idx = libc::if_nametoindex(cname.as_ptr());
            if idx == 0 {
                eprintln!("unknown interface");
                std::process::exit(1);
            }
            let mut sll: libc::sockaddr_ll = mem::zeroed();
            sll.sll_family = libc::AF_PACKET as u16;
            sll.sll_protocol = ETH_P_ALL.to_be();
            sll.sll_ifindex = idx as i32;
            let r = libc::bind(
                fd,
                &sll as *const _ as *const libc::sockaddr,
                mem::size_of::<libc::sockaddr_ll>() as u32,
            );
            if r < 0 {
                return Err(io::Error::last_os_error());
            }
        }

        // 2 s receive timeout so we can print periodically without threads
        let tv = libc::timeval { tv_sec: 2, tv_usec: 0 };
        libc::setsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_RCVTIMEO,
            &tv as *const _ as *const libc::c_void,
            mem::size_of::<libc::timeval>() as u32,
        );

        let mut buf = vec![0u8; 65536];
        let mut proto: HashMap<u8, u64> = HashMap::new();
        let mut by_src: HashMap<Ipv4Addr, (u64, u64)> = HashMap::new();
        let mut last = Instant::now();

        loop {
            let n = libc::recv(fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len(), 0);
            if n >= 34 && buf[12] == 0x08 && buf[13] == 0x00 {
                let n = n as usize;
                *proto.entry(buf[23]).or_default() += 1;
                let src = Ipv4Addr::new(buf[26], buf[27], buf[28], buf[29]);
                let e = by_src.entry(src).or_default();
                e.0 += 1;
                e.1 += n as u64;
            }
            if last.elapsed() >= Duration::from_secs(2) {
                let g = |p: u8| proto.get(&p).copied().unwrap_or(0);
                println!("\nTCP={} UDP={} ICMP={}", g(6), g(17), g(1));
                let mut v: Vec<_> = by_src.iter().collect();
                v.sort_by(|a, b| b.1 .1.cmp(&a.1 .1));
                for (ip, (p, b)) in v {
                    println!("  {:<15} {:>8} pkts {:>10} bytes", ip.to_string(), p, b);
                }
                last = Instant::now();
            }
        }
    }
}
