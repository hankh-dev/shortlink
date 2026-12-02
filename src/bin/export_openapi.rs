use std::{env, fs, path::Path};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let output_path = env::args()
        .nth(1)
        .unwrap_or_else(|| "docs/openapi.json".to_string());

    let openapi = shortlink::routes::build_openapi();
    let json = openapi.to_pretty_json()?;

    if let Some(parent) = Path::new(&output_path).parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }

    fs::write(&output_path, format!("{json}\n"))?;
    println!("Exported OpenAPI spec to {output_path}");
    Ok(())
}
