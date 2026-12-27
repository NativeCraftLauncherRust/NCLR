use std::{fs, path::Path};

fn directory(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => Ok(true),
        Ok(_) => Err(format!("{}: expected resource directory", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

// A crash between the two renames leaves the only installed tree here.
// Never treat an inaccessible destination as a missing one.
pub(super) fn recover(out: &Path, backup: &Path) -> Result<(), String> {
    let installed = directory(out)?;
    if directory(backup)? && !installed {
        fs::rename(backup, out)
            .map_err(|e| format!("restore {} to {}: {e}", backup.display(), out.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::{assemble_clean, assemble_from_jar_clean, swap_into_place};
    use std::fs;

    #[test]
    fn retry_after_interrupted_swap_preserves_the_only_installed_tree() {
        let root = std::env::temp_dir().join(format!(
            "nclr-recovery-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        for version in ["26.3", "26.4.1"] {
            let out = root.join(version);
            let backup = root.join(format!(".{version}.previous"));
            let staging = root.join(format!(".{version}.assembling"));
            let missing = root.join("missing");
            for case in 0..3 {
                if case == 0 {
                    fs::create_dir(&backup).unwrap();
                    fs::write(backup.join("marker"), version).unwrap();
                } else {
                    fs::rename(&out, &backup).unwrap();
                }
                match case {
                    0 => {
                        assert!(assemble_from_jar_clean(&missing, &missing, &missing, &out).is_err())
                    }
                    1 => assert!(
                        assemble_clean(&missing, &missing, &missing, &missing, &out).is_err()
                    ),
                    _ => assert!(swap_into_place(&missing, &out).is_err()),
                }
                assert_eq!(fs::read_to_string(out.join("marker")).unwrap(), version);
                assert!(!backup.exists());
            }
            fs::create_dir_all(&staging).unwrap();
            fs::write(staging.join("marker"), "new").unwrap();
            swap_into_place(&staging, &out).unwrap();
            assert_eq!(fs::read_to_string(out.join("marker")).unwrap(), "new");
            assert!(!backup.exists());
        }
        fs::remove_dir_all(root).unwrap();
    }
}
