use std::error::Error;
use std::path::Path;

use wz_core::ms;

fn main() -> Result<(), Box<dyn Error>> {
    let path = std::env::args()
        .nth(1)
        .ok_or("expected an MS archive path")?;
    let source = wz_pool::open_file_arc(Path::new(&path))?;
    let raw_names: Vec<String> = if ms::probe_v2(source.as_ref(), &path).is_ok() {
        match ms::read_v2(&source, &path) {
            Ok(file) => file.entries.into_iter().map(|entry| entry.name).collect(),
            Err(v2_err) => match ms::read(&source, &path) {
                Ok(file) => file.entries.into_iter().map(|entry| entry.name).collect(),
                Err(_) => return Err(v2_err.into()),
            },
        }
    } else {
        ms::read(&source, &path)?
            .entries
            .into_iter()
            .map(|entry| entry.name)
            .collect()
    };
    let names: Vec<String> = raw_names
        .into_iter()
        .map(|name| name.replace('\\', "/"))
        .collect();
    println!("{}", serde_json::to_string(&names)?);
    Ok(())
}
