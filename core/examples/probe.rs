//! Look at a real server without the window:
//! cargo run --release --example probe -- <server> <instance> [trial]

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use smm_core::modrinth::{Known, Modrinth};
use smm_core::pack::{Pack, Roots};
use smm_core::plan::{Change, Planner};
use smm_core::process::{self, Launch};
use smm_core::{config, export, java, trial};

fn main() -> smm_core::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let roots = Roots::new(PathBuf::from(&args[0]), Some(PathBuf::from(&args[1])));
    let scratch = std::env::temp_dir().join("smm-probe");
    let modrinth = Modrinth::new(scratch.join("cache"));

    let start = Instant::now();
    let pack = Pack::load(&roots)?;
    println!(
        "{:?} loaded {} mods in {:?}",
        pack.info,
        pack.mods.len(),
        start.elapsed()
    );

    let start = Instant::now();
    let mut hashes: Vec<String> = Vec::new();
    for m in &pack.mods {
        hashes.extend([&m.server, &m.instance].into_iter().flatten().map(|p| p.sha512.clone()));
    }
    let known = Known {
        by_hash: modrinth.identify(&hashes)?,
    };
    let updates = modrinth.updates(&known.by_hash, &smm_core::modrinth::Target::of(&pack.info), false)?;
    println!("modrinth in {:?}", start.elapsed());

    for m in &pack.mods {
        let hash = &m.any().expect("listed mods are somewhere").1.sha512;
        let fields: usize = m
            .configs
            .iter()
            .filter_map(|c| config::open(&roots, c).ok())
            .map(|d| d.fields.len())
            .sum();
        println!(
            "{:<24} {:?} differs={} missing={:?} needs={:?} known={} update={:?} configs={} fields={}",
            m.id,
            m.side,
            m.differs(),
            m.missing,
            m.needs,
            known.by_hash.contains_key(hash),
            updates.get(hash).map(|v| &v.version_number),
            m.configs.len(),
            fields
        );
    }

    std::fs::create_dir_all(&scratch).expect("the temporary folder is writable");
    println!(
        "exported {}",
        export::mrpack(&roots, &pack, &known, &scratch.join("pack.mrpack"))?
    );
    println!(
        "running={} flags={:?}",
        process::world_in_use(&roots.server),
        process::script_flags(&roots.server)
    );

    if args.get(2).map(String::as_str) != Some("trial") {
        return Ok(());
    }

    let java = java::find(None, java::required(&roots.server, &pack.info))?;
    println!("{java:?}");
    let launch = Launch {
        java: java.path,
        folder: roots.server.clone(),
        pre: pack.info.pre.clone(),
        args: pack.info.args.clone(),
        stop: pack.info.platform.stop().to_owned(),
        memory_mb: 4096,
        flags: process::script_flags(&roots.server),
    };
    let planner = Planner {
        roots: &roots,
        pack: &pack,
        known: &known,
        modrinth: &modrinth,
        beta: false,
    };
    let update_all: Vec<Change> = pack
        .mods
        .iter()
        .filter_map(|m| {
            let v = updates.get(&m.any()?.1.sha512)?;
            Some(Change::Update {
                id: m.id.clone(),
                version: v.id.clone(),
            })
        })
        .collect();

    for (name, changes) in [
        ("update all", update_all),
        ("remove knot", vec![Change::Remove { id: "knot".into() }]),
        (
            "remove sqlite-jdbc",
            vec![Change::Remove {
                id: "sqlite-jdbc".into(),
            }],
        ),
    ] {
        let start = Instant::now();
        let outcome = planner.plan(&changes).and_then(|ops| {
            let folder = scratch.join("trial");
            let _ = std::fs::remove_dir_all(&folder);
            println!(
                "{name}: {:?}",
                ops.iter().map(|o| o.rel().to_owned()).collect::<Vec<_>>()
            );
            trial::run(
                &roots.server,
                &pack.info,
                &ops,
                &launch,
                &folder,
                &AtomicBool::new(false),
            )
        });
        println!("{name}: {outcome:?} in {:?}", start.elapsed());
    }

    Ok(())
}
