// Rust (aya) loader for ../../bpf/xdp_count.bpf.o
// Build: cargo build --release
// Run:   sudo ./target/release/xdp <iface> [path/to/xdp_count.bpf.o]
use std::net::Ipv4Addr;
use std::time::Duration;

use anyhow::{Context, Result};
use aya::maps::{Array, HashMap, MapData};
use aya::programs::{Xdp, XdpFlags};
use aya::{Ebpf, Pod};

#[repr(C)]
#[derive(Clone, Copy)]
struct StatVal {
    pkts: u64,
    bytes: u64,
}
unsafe impl Pod for StatVal {}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let iface = args.next().context("usage: xdp <iface> [obj]")?;
    let obj = args.next().unwrap_or_else(|| "../bpf/xdp_count.bpf.o".into());

    let mut bpf = Ebpf::load_file(&obj).with_context(|| format!("load {obj}"))?;

    let prog: &mut Xdp = bpf
        .program_mut("xdp_count")
        .context("program xdp_count not found")?
        .try_into()?;
    prog.load()?;
    // generic (SKB) mode works on any NIC, including VMware virtual adapters
    prog.attach(&iface, XdpFlags::SKB_MODE)?;
    println!("XDP attached to {iface} - Ctrl-C to detach");

    let src_stats: HashMap<&MapData, u32, StatVal> =
        HashMap::try_from(bpf.map("src_stats").context("src_stats")?)?;
    let proto: Array<&MapData, u64> =
        Array::try_from(bpf.map("proto_pkts").context("proto_pkts")?)?;

    let mut tick = tokio::time::interval(Duration::from_secs(2));
    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => { println!("\ndetaching"); break; }
            _ = tick.tick() => {
                let g = |k: u32| proto.get(&k, 0).unwrap_or(0);
                println!("\nTCP={} UDP={} ICMP={}", g(6), g(17), g(1));
                for item in src_stats.iter() {
                    if let Ok((key, v)) = item {
                        // key is network-order bytes read as a native u32
                        let ip = Ipv4Addr::from(key.to_ne_bytes());
                        println!("  {:<15} {:>8} pkts {:>10} bytes", ip.to_string(), v.pkts, v.bytes);
                    }
                }
            }
        }
    }
    Ok(())   // dropping `bpf` detaches the program
}
