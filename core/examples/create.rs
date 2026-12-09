//! Make a server or a network without the window:
//! cargo run --release --example create -- <platform> <minecraft> <folder> <port>
//! cargo run --release --example create -- network <minecraft> <folder> <port> <server> [server...]
//! cargo run --release --example create -- reinstall <minecraft> <folder> <platform> [new-world]

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use smm_core::create::{self, Blueprint};
use smm_core::modrinth::Http;
use smm_core::pack::ServerInfo;
use smm_core::platform::Platform;
use smm_core::{java, network};

fn main() -> smm_core::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let fetch = Http::default();
    let folder = PathBuf::from(&args[2]);
    let cancel = AtomicBool::new(false);

    if args[0] == "reinstall" {
        let platform: Platform = serde_json::from_value(serde_json::json!(args[3])).expect("a platform");
        let java = java::find(None, java::assumed(&args[1]))?.path;
        let start = Instant::now();
        let aside = create::reinstall(
            &fetch,
            &Blueprint {
                platform,
                minecraft: args[1].clone(),
                folder: folder.clone(),
                port: 0,
                online_mode: false,
                eula: true,
                loader: String::new(),
            },
            args.get(4).is_none(),
            &java,
            &|s| println!("  {s} at {:.0}s", start.elapsed().as_secs_f32()),
            &cancel,
        )?;
        println!("{:?}, the old one in {}", ServerInfo::read(&folder)?, aside.display());
        return Ok(());
    }

    let port: u16 = args[3].parse().expect("a port");
    let make = |platform: Platform, folder: PathBuf, port: u16| -> smm_core::Result<ServerInfo> {
        let needs = if platform.proxy() { 21 } else { java::assumed(&args[1]) };
        let java = java::find(None, needs)?.path;
        let start = Instant::now();
        let info = create::create(
            &fetch,
            &Blueprint {
                platform,
                minecraft: args[1].clone(),
                folder,
                port,
                online_mode: false,
                eula: true,
                loader: String::new(),
            },
            &java,
            &|s| println!("  {s} at {:.0}s", start.elapsed().as_secs_f32()),
            &cancel,
        )?;
        println!("{platform:?} ready in {:.0}s: {info:?}", start.elapsed().as_secs_f32());
        Ok(info)
    };

    if args[0] == "sync" {
        let code = network::configure_proxy(&folder, false)?;
        println!("{code} {:?}", network::read(&folder)?);
        return Ok(());
    }

    if args[0] != "network" {
        let platform: Platform = serde_json::from_value(serde_json::json!(args[0])).expect("a platform");
        println!(
            "versions: {:?}",
            create::versions(&fetch, platform).map(|v| v.into_iter().take(5).collect::<Vec<_>>())
        );
        make(platform, folder, port)?;
        return Ok(());
    }

    let proxy = folder.join("proxy");
    make(Platform::Velocity, proxy.clone(), port)?;
    let net = network::read(&proxy)?;

    for (i, name) in args[4..].iter().enumerate() {
        let server = folder.join(name);
        let server_port = port + 1 + u16::try_from(i).expect("few servers");
        make(Platform::Paper, server.clone(), server_port)?;
        network::link(&server, Platform::Paper, &net.code, net.online_mode, true)?;
        network::put_server(&proxy, name, &format!("127.0.0.1:{server_port}"))?;
    }

    println!("{:?}", network::read(&proxy)?);

    Ok(())
}
