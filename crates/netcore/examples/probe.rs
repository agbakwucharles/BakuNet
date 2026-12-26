//! Manual check of the networking primitives against real targets:
//! `cargo run -p bakunet-netcore --example probe -- ifaces|neighbors|mdns|ssdp|ping HOST|trace HOST|dns NAME TYPE`

use bakunet_netcore::*;
use std::time::Duration;

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize| args.get(i).map(String::as_str).unwrap_or_default();
    let ifaces = tokio::task::spawn_blocking(iface::list).await.expect("interface task");
    let default = ifaces.iter().find(|i| i.is_default);
    let wait = Duration::from_secs(4);
    match arg(0) {
        "ifaces" => ifaces.iter().for_each(|i| println!("{i:#?}")),
        "neighbors" => neighbors::table().await?.iter().for_each(|n| println!("{n:?}")),
        "mdns" => mdns::discover(&default.expect("default interface").name, wait).await?.iter().for_each(|d| println!("{d:#?}")),
        "ssdp" => {
            let local = default.and_then(|i| i.ipv4.first()).expect("IPv4 address").ip;
            if let std::net::IpAddr::V4(v4) = local {
                println!("{:#?}", ssdp::discover(v4, wait).await?);
            }
        }
        "nodes6" => println!("{:?}", icmp::ping_all_nodes_v6(default.expect("default interface").index, wait).await?),
        "ping" => {
            let ip = dns::resolve_host(arg(1), wait).await?[0];
            for _ in 0..3 {
                println!("{:?}", icmp::ping(icmp::Probe::new(ip, Duration::from_secs(1))).await?);
            }
        }
        "trace" => {
            let ip = dns::resolve_host(arg(1), wait).await?[0];
            let opts = trace::Options { max_hops: 20, probes: 3, timeout: Duration::from_secs(1), scope_id: 0 };
            println!("reached: {}", trace::run(ip, opts, &CancellationToken::new(), |h| println!("{h:?}")).await?);
        }
        "dns" => {
            let kind = serde_json::from_value(arg(2).to_uppercase().into()).unwrap_or(dns::Kind::A);
            println!("{:#?}", dns::Resolver::system(wait)?.lookup(arg(1), kind).await?);
        }
        _ => eprintln!("usage: probe ifaces|neighbors|mdns|ssdp|nodes6|ping HOST|trace HOST|dns NAME TYPE"),
    }
    Ok(())
}
