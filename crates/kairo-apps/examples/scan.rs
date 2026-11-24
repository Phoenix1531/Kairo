//! Prints what a scan of this computer finds: `cargo run -p kairo-apps --example scan`.

fn main() {
    let env = kairo_apps::Env::system().expect("no home folder");
    let started = std::time::Instant::now();
    let scan = kairo_apps::scan(&env);
    let mb = |b: u64| b as f64 / 1e6;
    let mut apps = scan.apps.clone();
    apps.sort_by_key(|a| std::cmp::Reverse(a.total_bytes()));
    println!("{} apps in {:.1}s", apps.len(), started.elapsed().as_secs_f64());
    for a in &apps {
        println!(
            "{:9.1} MB  {:8} {:12?} {:30} prog {:8.1} data {:8.1}  {:?}",
            mb(a.total_bytes()), a.source.label(), a.origin, a.name, mb(a.program_bytes), mb(a.data_bytes()),
            a.locations.iter().filter(|l| l.kind != kairo_apps::Kind::Program).map(|l| l.path.display().to_string()).collect::<Vec<_>>()
        );
        if let kairo_apps::Removal::Command { command, also_removes } = &a.removal {
            let command = command.display();
            if !also_removes.is_empty() || command.len() > 60 {
                println!("             {command}  also: {also_removes:?}");
            }
        }
    }
    let running = kairo_apps::proc::Running::now();
    let open: Vec<&str> = scan.apps.iter().filter(|a| running.includes(a)).map(|a| a.name.as_str()).collect();
    println!("\nopen now: {open:?}");
    println!("\n{} leftovers", scan.leftovers.len());
    for l in &scan.leftovers {
        println!("{:9.1} MB  {:40} {:?} {:?}", mb(l.bytes()), l.title, l.reason, l.locations.iter().map(|l| l.path.display().to_string()).take(3).collect::<Vec<_>>());
    }
    println!("\ntools");
    for t in &scan.tools {
        println!("{:9.1} MB  {:30} {:?}", mb(t.bytes()), t.name, t.cleanup);
    }
    println!("\nruntimes");
    for r in &scan.runtimes {
        println!("{:9.1} MB  {:?} x{} unused {:?} {:?}", mb(r.bytes), r.source, r.count, r.unused, r.command);
    }
}
