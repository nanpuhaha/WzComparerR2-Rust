use std::error::Error;
use std::path::Path;

use wz_core::ms;

fn main() -> Result<(), Box<dyn Error>> {
    let path = std::env::args()
        .nth(1)
        .ok_or("expected an MS archive path")?;
    let source = wz_pool::open_file_arc(Path::new(&path))?;
    let names: Vec<String> = if ms::probe_v2(source.as_ref(), &path).is_ok() {
        ms::read_v2(&source, &path)?
            .entries
            .into_iter()
            .map(|entry| entry.name.replace('\\', "/"))
            .collect()
    } else {
        ms::read(&source, &path)?
            .entries
            .into_iter()
            .map(|entry| entry.name.replace('\\', "/"))
            .collect()
    };
    println!("{}", serde_json::to_string(&names)?);
    Ok(())
}
