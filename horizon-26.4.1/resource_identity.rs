// Read the player's verified JAR. No active game session exists during assembly.
pub fn resource_identity(jar: &Path) -> Result<(&'static str, i32), String> {
    let file = File::open(jar).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    let entry = archive.by_name("version.json").map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    entry.take(65537).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() > 65536 { return Err("oversized version.json".into()); }
    let doc: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    match (doc["id"].as_str(), doc["world_version"].as_i64(), doc["protocol_version"].as_i64()) {
        (Some("26.3"), Some(5023), Some(777)) => Ok(("26.3", 5023)),
        (Some("26.4.1"), Some(5141), Some(779)) => Ok(("26.4.1", 5141)),
        _ => Err("unsupported or inconsistent game resource version".into()),
    }
}

#[cfg(test)]
#[test]
fn resource_identity_matches_client_jar() {
    use std::io::Write;
    let path = std::env::temp_dir().join(format!("nclr-identity-{}.jar", std::process::id()));
    let probe = |raw: &[u8]| {
        let file = File::create_new(&path).unwrap();
        let mut jar = zip::ZipWriter::new(file);
        jar.start_file("version.json", zip::write::SimpleFileOptions::default()).unwrap();
        jar.write_all(raw).unwrap();
        drop(jar.finish().unwrap());
        let result = resource_identity(&path);
        std::fs::remove_file(&path).unwrap();
        result
    };
    for (name, data, wire) in [("26.3", 5023, 777), ("26.4.1", 5141, 779)] {
        let doc = |d, w| serde_json::json!({
            "id": name, "world_version": d, "protocol_version": w,
        }).to_string();
        assert_eq!(probe(doc(data, wire).as_bytes()).unwrap(), (name, data));
        assert!(probe(doc(data, 1556 - wire).as_bytes()).is_err());
        assert!(probe(doc(10164 - data, wire).as_bytes()).is_err());
    }
    assert!(probe(b"{}").is_err());
    assert!(probe(&vec![b' '; 65537]).is_err());
}
