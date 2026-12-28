mod library;

fn main() -> anyhow::Result<()> {
    let roots = std::env::args_os()
        .skip(1)
        .map(std::path::PathBuf::from)
        .collect::<Vec<_>>();
    let mut videos = Vec::new();
    for root in &roots {
        let inventory = library::discover(root);
        eprintln!(
            "{}: {} videos, {} companion files",
            root.display(),
            inventory.videos.len(),
            inventory.companions.len()
        );
        videos.extend(inventory.videos);
    }
    for (id, files) in library::group(videos) {
        let kind = if files[0].series {
            library::Kind::Series
        } else {
            library::Kind::Movie
        };
        println!("{} {} {}", serde_json::to_string(&kind)?, id, files.len());
    }
    Ok(())
}
