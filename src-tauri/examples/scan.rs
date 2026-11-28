// Prints a real scan of this machine. Read-only: deletes nothing.
fn main() {
    let home = sift_lib::util::home();
    let cfg = sift_lib::config::load(&sift_lib::config::path(&home));
    let r = sift_lib::scan::scan_all(&home, &cfg, &|p| {
        if let sift_lib::model::Progress::Area { area, size, .. } = p {
            eprintln!("done: {area} {:.1} GB", size as f64 / 1e9)
        }
    });
    for i in r.items.iter().filter(|i| i.area == "apps") {
        println!("APP {:>8.2} GB {:<9} {:<6} {:<32} {} | {}", i.size as f64 / 1e9, i.kind.unwrap_or("?"), if i.locked { "LOCKED" } else { "" }, i.name, i.meta.as_deref().unwrap_or(""), i.children.iter().map(|c| format!("{}={}", c.name, c.path.as_deref().unwrap_or(""))).collect::<Vec<_>>().join(", "));
    }
    for i in r.items.iter().filter(|i| i.area != "apps") {
        println!("{:>8.1} GB  {:<8} {:<16} {}", i.size as f64 / 1e9, format!("{:?}", i.risk), i.group, i.name);
    }
    eprintln!("errors: {:?}", r.errors);
    eprintln!("disk: {:?}", r.disk);
}
