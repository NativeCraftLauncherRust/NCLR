use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::signature::{Ed25519KeyPair, KeyPair};
use sha2::{Digest, Sha256};

const CONTENT: &str = "id='touch_controller'\nname='TouchController'\nversion='1.0.0'\napi='0.2'\nside='client'\ncapabilities=['registries']\n";

fn signer() -> Ed25519KeyPair {
    Ed25519KeyPair::from_seed_unchecked(&[42; 32]).unwrap()
}

fn hash(contents: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(contents))
}

fn sign(payload: &Value, key: &Ed25519KeyPair) -> String {
    let bytes = serde_json::to_vec(payload).unwrap();
    json!({
        "payload": URL_SAFE_NO_PAD.encode(&bytes),
        "signature": URL_SAFE_NO_PAD.encode(key.sign(&bytes).as_ref()),
    })
    .to_string()
}

fn settings(temp: &tempfile::TempDir) -> Settings {
    Settings {
        support: temp.path().join("Application Support"),
        game_home: temp.path().join("Documents"),
        public_key: URL_SAFE_NO_PAD.encode(signer().public_key().as_ref()),
        root_url: None,
        minimum_revision: 0,
        nclr_version: Some("1.0.0".into()),
        platform: "ipados".into(),
        wasm_standard_library: true,
    }
}

#[test]
#[ignore = "requires NCLR_COMMUNITY_TEST_INDEX with a live Registry snapshot"]
fn live_registry_snapshot_verifies_with_the_launcher_trust_anchor() {
    let raw_path = std::env::var_os("NCLR_COMMUNITY_TEST_INDEX")
        .expect("set the directory containing root.json, catalog.json and revocations.json");
    let path = Path::new(&raw_path);
    let temp = tempfile::tempdir().unwrap();
    let mut config = settings(&temp);
    config.public_key = "gjKwH-bAsVsl-Yfq3OIoUStIHS3dhGpwvX7hBH2GJ9A".into();
    config.root_url = Some(registry::DEFAULT_ROOT.into());
    config.minimum_revision = 6;
    let mut client = Client::open(config).unwrap();
    client
        .accept(Wire {
            envelope: fs::read_to_string(path.join("root.json")).unwrap(),
            catalog: fs::read_to_string(path.join("catalog.json")).unwrap(),
            revocations: fs::read_to_string(path.join("revocations.json")).unwrap(),
        })
        .unwrap();
    let snapshot = client.snapshot.as_ref().unwrap();
    assert!(snapshot.revision >= 6);
    assert!(!snapshot.projects.is_empty());
}

fn snapshot(revision: u64, projects: Vec<Value>, revocations: Vec<Value>) -> Wire {
    let descriptors: serde_json::Map<_, _> = projects
        .iter()
        .map(|project| {
            let id = project["id"].as_str().unwrap();
            (
                id.to_owned(),
                json!({
                    "path": format!("snapshots/{revision}/mods/{id}.json.zst"),
                    "sha256": "a".repeat(64), "size": 1,
                }),
            )
        })
        .collect();
    let catalog = json!({
        "schemaVersion": 2, "revision": revision,
        "categories": [{"id":"utility","name":"Utilities","nameZh":"实用工具"}],
        "mods": projects,
    })
    .to_string();
    let revocations = json!({"schemaVersion": 2, "revocations": revocations}).to_string();
    let file = |name, text: &str| {
        json!({
            "path": format!("snapshots/{revision}/{name}"), "sha256": hash(text), "size": text.len(),
        })
    };
    let envelope = sign(
        &json!({
            "schemaVersion": 2, "revision": revision, "generatedAt": "2026-12-02T00:00:00Z",
            "catalog": file("catalog.json.zst", "unused zstd fixture descriptor"),
            "catalogJson": file("catalog.json", &catalog),
            "revocations": file("revocations.json", &revocations),
            "mods": descriptors,
        }),
        &signer(),
    );
    Wire {
        envelope,
        catalog,
        revocations,
    }
}

fn revocation() -> Value {
    json!({
        "projectId":"touch-controls", "version":"1.0.0",
        "reason":"Test revocation", "revokedAt":"2026-12-02T00:00:00Z",
    })
}

fn project(manifest: &str, bytes: &[u8]) -> Value {
    let manifest = manifest::Manifest::parse(manifest).unwrap();
    let wasm = manifest.wasm.map(|info| {
        let mut body = json!({
            "sha512": info.sha512(), "toolchain": info.toolchain(),
            "side": manifest.side, "linked": info.linked(),
        });
        if let Some(value) = info.built_with() {
            body["builtWith"] = json!(value);
        }
        if let Some(value) = manifest.wasm_memory_mib {
            body["memoryMiB"] = json!(value);
        }
        body
    });
    json!({
        "id":"touch-controls", "internalId": manifest.id, "name":"TouchController", "status":"published",
        "summary":"触控控制", "description":"Test catalog project", "license":"MIT",
        "authors":["Test author"], "category":"utility", "tags":["touch"],
        "versions":[{
            "version":manifest.version, "channel":"stable", "publishedAt":"2026-12-02T00:00:00Z",
            "gameVersions":["26.3"], "nclrVersions":[], "apiVersion":manifest.api, "platforms":["ios"],
            "wasm":wasm, "capabilities":manifest.capabilities, "dependencies":[], "conflicts":[],
            "changelog":"Test publication",
            "available":true, "revoked":false,
            "file":{"id":"touch-test", "name":"touch-test.hmod", "size":bytes.len(), "sha256":hash(bytes),
                "url":"https://nclauncher.top/files/touch-test"
            },
        }],
    })
}

#[test]
fn signature_and_artifact_mismatch_leave_the_previous_snapshot() {
    let temp = tempfile::tempdir().unwrap();
    let mut client = Client::open(settings(&temp)).unwrap();
    client.accept(snapshot(4, vec![], vec![])).unwrap();
    let mut candidate = snapshot(5, vec![], vec![]);
    candidate.revocations.push(' ');
    assert!(client.accept(candidate).unwrap_err().contains("SHA-256"));
    assert_eq!(client.snapshot.as_ref().unwrap().revision, 4);

    let mut wrong = snapshot(5, vec![], vec![]);
    let mut envelope: Value = serde_json::from_str(&wrong.envelope).unwrap();
    let payload = URL_SAFE_NO_PAD
        .decode(envelope["payload"].as_str().unwrap())
        .unwrap();
    let outsider = Ed25519KeyPair::from_seed_unchecked(&[41; 32]).unwrap();
    envelope["signature"] = json!(URL_SAFE_NO_PAD.encode(outsider.sign(&payload).as_ref()));
    wrong.envelope = envelope.to_string();
    assert!(
        client
            .accept(wrong)
            .unwrap_err()
            .contains("invalid Ed25519")
    );
    assert_eq!(
        Client::open(settings(&temp))
            .unwrap()
            .snapshot
            .unwrap()
            .revision,
        4
    );
}

#[test]
fn registry_file_names_accept_unicode_but_not_paths() {
    let bytes = package::test_archive(CONTENT);

    let temp = tempfile::tempdir().unwrap();
    let mut client = Client::open(settings(&temp)).unwrap();
    let mut entry = project(CONTENT, &bytes);
    entry["versions"][0]["file"]["name"] = json!("最终之剑_NCLR_MC26.3_v1.1.2.hmod");
    client.accept(snapshot(1, vec![entry], vec![])).unwrap();

    let temp = tempfile::tempdir().unwrap();
    let mut client = Client::open(settings(&temp)).unwrap();
    let mut entry = project(CONTENT, &bytes);
    entry["versions"][0]["file"]["name"] = json!("../最终之剑.hmod");
    client.accept(snapshot(1, vec![entry], vec![])).unwrap();
    assert!(client.snapshot.as_ref().unwrap().projects.is_empty());
    assert_eq!(client.snapshot.as_ref().unwrap().quarantined.len(), 1);
    assert!(client.snapshot.as_ref().unwrap().quarantined[0]
        .reason
        .contains("file.name"));
}

#[test]
fn registry_accepts_large_packages_up_to_limit_and_isolates_oversized() {
    let bytes = package::test_archive(CONTENT);
    let mut entry = project(CONTENT, &bytes);

    // The real TaCZ 0.1.27 release that exposed the old 32 MiB cap.
    entry["versions"][0]["file"]["size"] = json!(45_839_926u64);
    let temp = tempfile::tempdir().unwrap();
    let mut client = Client::open(settings(&temp)).unwrap();
    client.accept(snapshot(1, vec![entry.clone()], vec![])).unwrap();
    assert_eq!(client.snapshot.as_ref().unwrap().revision, 1);

    // Inclusive upper boundary on a fresh client (published versions are immutable).
    entry["versions"][0]["file"]["size"] = json!(registry::MAX_PACKAGE);
    let boundary_temp = tempfile::tempdir().unwrap();
    let mut boundary = Client::open(settings(&boundary_temp)).unwrap();
    boundary
        .accept(snapshot(1, vec![entry.clone()], vec![]))
        .unwrap();
    assert_eq!(boundary.snapshot.as_ref().unwrap().revision, 1);

    // One byte over the cap quarantines only that release and still accepts
    // the newer signed revision.
    entry["versions"][0]["file"]["size"] = json!(registry::MAX_PACKAGE + 1);
    boundary
        .accept(snapshot(2, vec![entry], vec![]))
        .unwrap();
    let snapshot = boundary.snapshot.as_ref().unwrap();
    assert_eq!(snapshot.revision, 2);
    assert!(snapshot.projects.is_empty());
    assert!(snapshot.quarantined[0]
        .reason
        .contains(&format!("file.size={}", registry::MAX_PACKAGE + 1)));
}

#[test]
fn malformed_release_keeps_valid_sibling() {
    let bytes = package::test_archive(CONTENT);
    let mut entry = project(CONTENT, &bytes);
    let mut bad = entry["versions"][0].clone();
    bad["version"] = json!("1.0.1");
    bad["file"]["size"] = json!("invalid");
    entry["versions"].as_array_mut().unwrap().push(bad);
    let temp = tempfile::tempdir().unwrap();
    let mut client = Client::open(settings(&temp)).unwrap();
    client.accept(snapshot(1, vec![entry], vec![])).unwrap();
    let current = client.snapshot.as_ref().unwrap();
    assert_eq!(current.projects[0].versions.len(), 1);
    assert_eq!(current.projects[0].versions[0].version, "1.0.0");
    assert_eq!(current.quarantined.len(), 1);
    assert_eq!(current.quarantined[0].version.as_deref(), Some("1.0.1"));
}

#[test]
fn one_bad_release_does_not_block_other_projects() {
    let bytes = package::test_archive(CONTENT);
    let mut good = project(CONTENT, &bytes);
    good["id"] = json!("good-controls");
    good["internalId"] = json!("good_controller");
    good["versions"][0]["file"]["id"] = json!("good-file");
    good["versions"][0]["file"]["url"] = json!("https://nclauncher.top/files/good-file");

    let mut bad = project(CONTENT, &bytes);
    bad["id"] = json!("bad-controls");
    bad["internalId"] = json!("bad_controller");
    bad["versions"][0]["file"]["id"] = json!("bad-file");
    bad["versions"][0]["file"]["url"] = json!("https://nclauncher.top/files/bad-file");
    bad["versions"][0]["file"]["name"] = json!("tacz(7).hmod");

    let temp = tempfile::tempdir().unwrap();
    let mut client = Client::open(settings(&temp)).unwrap();
    client
        .accept(snapshot(1, vec![good, bad], vec![]))
        .unwrap();
    let snapshot = client.snapshot.as_ref().unwrap();
    assert_eq!(snapshot.projects.len(), 1);
    assert_eq!(snapshot.projects[0].id, "good-controls");
    assert!(snapshot.quarantined.iter().any(|entry| {
        entry.project_id == "bad-controls" && entry.reason.contains("file.name")
    }));
}

#[test]
fn replaced_release_is_isolated_without_blocking_other_projects() {
    let bytes = package::test_archive(CONTENT);
    let stable = || {
        let mut entry = project(CONTENT, &bytes);
        entry["id"] = json!("stable-controls");
        entry["internalId"] = json!("stable_controller");
        entry["versions"][0]["file"]["id"] = json!("stable-file");
        entry["versions"][0]["file"]["url"] = json!("https://nclauncher.top/files/stable-file");
        entry
    };
    let other = || {
        let mut entry = project(CONTENT, &bytes);
        entry["id"] = json!("other-controls");
        entry["internalId"] = json!("other_controller");
        entry["versions"][0]["file"]["id"] = json!("other-file");
        entry["versions"][0]["file"]["url"] = json!("https://nclauncher.top/files/other-file");
        entry
    };

    let temp = tempfile::tempdir().unwrap();
    let mut client = Client::open(settings(&temp)).unwrap();
    client
        .accept(snapshot(1, vec![stable(), other()], vec![]))
        .unwrap();

    let mut replaced = stable();
    replaced["versions"][0]["file"]["sha256"] = json!("b".repeat(64));
    client
        .accept(snapshot(2, vec![replaced, other()], vec![]))
        .unwrap();
    let snapshot = client.snapshot.as_ref().unwrap();
    assert_eq!(snapshot.projects.len(), 1);
    assert_eq!(snapshot.projects[0].id, "other-controls");
    assert!(snapshot.quarantined.iter().any(|entry| {
        entry.project_id == "stable-controls"
            && entry.version.as_deref() == Some("1.0.0")
            && entry.reason.contains("removed or replaced")
    }));
}

#[test]
fn refresh_reuses_a_verified_snapshot_only_for_the_same_signed_root() {
    let temp = tempfile::tempdir().unwrap();
    let bytes = package::test_archive(CONTENT);
    let entry = project(CONTENT, &bytes);
    let current = snapshot(8, vec![entry.clone()], vec![]);
    let mut client = Client::open(settings(&temp)).unwrap();
    let targets = |wire: &Wire| Command::Targets {
        envelope: wire.envelope.clone(),
    };

    assert!(client.execute(targets(&current)).unwrap()["catalog"].is_object());
    assert!(client.verified_at.is_none());
    client.accept(current).unwrap();
    let mut client = Client::open(settings(&temp)).unwrap();
    assert!(client.verified_at.is_none());
    let current = snapshot(8, vec![entry.clone()], vec![]);
    let stage = client.settings.support.join("staging/example.part");
    fs::write(&stage, &bytes).unwrap();
    let install = || install_command("install", &bytes, &stage, None);
    assert!(client.execute(install()).unwrap_err().contains("Refresh"));
    assert_eq!(
        client.execute(targets(&current)).unwrap(),
        json!({"unchanged": true})
    );
    client.execute(Command::Inventory).unwrap();
    client
        .execute(install_command("plan", &bytes, &stage, None))
        .unwrap();

    let mut wrong = snapshot(8, vec![entry.clone()], vec![]);
    let mut envelope: Value = serde_json::from_str(&wrong.envelope).unwrap();
    envelope["signature"] = json!(URL_SAFE_NO_PAD.encode([0; 64]));
    wrong.envelope = envelope.to_string();
    assert!(client.execute(targets(&wrong)).unwrap_err().contains("invalid Ed25519"));
    assert!(client.execute(install()).unwrap_err().contains("Refresh"));

    let replacement = snapshot(8, vec![entry.clone()], vec![revocation()]);
    assert!(client.execute(targets(&replacement)).unwrap_err().contains("reused"));
    let rollback = snapshot(7, vec![entry.clone()], vec![]);
    assert!(client.execute(targets(&rollback)).unwrap_err().contains("rollback"));

    let newer = snapshot(9, vec![entry], vec![revocation()]);
    let artifacts = client.execute(targets(&newer)).unwrap();
    assert!(artifacts["catalog"].is_object() && artifacts["revocations"].is_object());
    assert!(client.execute(install()).unwrap_err().contains("Refresh"));
    client.accept(newer).unwrap();
    assert!(client.execute(install()).unwrap_err().contains("revoked"));
}

#[test]
fn cache_blocks_rollback_revision_reuse_and_dropped_revocations_after_restart() {
    let temp = tempfile::tempdir().unwrap();
    let mut client = Client::open(settings(&temp)).unwrap();
    client
        .accept(snapshot(8, vec![], vec![revocation()]))
        .unwrap();
    drop(client);
    let mut client = Client::open(settings(&temp)).unwrap();
    assert!(
        client
            .accept(snapshot(7, vec![], vec![]))
            .unwrap_err()
            .contains("rollback")
    );
    assert!(
        client
            .accept(snapshot(8, vec![], vec![]))
            .unwrap_err()
            .contains("reused")
    );
    assert!(
        client
            .accept(snapshot(9, vec![], vec![]))
            .unwrap_err()
            .contains("removed")
    );
    client
        .accept(snapshot(9, vec![], vec![revocation()]))
        .unwrap();
    assert_eq!(client.snapshot.unwrap().revision, 9);
}

#[test]
fn rejects_path_rewriting_missing_key_and_unsafe_redirects() {
    let temp = tempfile::tempdir().unwrap();
    let mut no_key = settings(&temp);
    no_key.public_key.clear();
    assert!(Client::open(no_key).is_err());
    let client = Client::open(settings(&temp)).unwrap();
    let wire = snapshot(1, vec![], vec![]);
    let envelope: Value = serde_json::from_str(&wire.envelope).unwrap();
    let mut payload: Value = serde_json::from_slice(
        &URL_SAFE_NO_PAD
            .decode(envelope["payload"].as_str().unwrap())
            .unwrap(),
    )
    .unwrap();
    payload["catalogJson"]["path"] = json!("snapshots/1/../../untrusted.json");
    assert!(
        client
            .trust
            .targets(&sign(&payload, &signer()), None)
            .is_err()
    );

    let github = "https://github.com/owner/repo/releases/download/v1/file.hmod";
    assert!(registry::asset_redirect_allowed(
        github,
        "https://release-assets.githubusercontent.com/123?sig=test"
    ));
    assert!(!registry::asset_redirect_allowed(
        github,
        "https://release-assets.githubusercontent.com.attacker.net/123"
    ));
    assert!(!registry::asset_redirect_allowed(
        github,
        "https://127.0.0.1/file.hmod"
    ));
    assert!(!registry::asset_redirect_allowed(
        github,
        "http://github.com/file.hmod"
    ));
    assert!(!registry::asset_redirect_allowed(
        "https://mirror.example.com/file.hmod",
        github
    ));
}

#[test]
fn links_carry_only_registry_ids_and_an_optional_version() {
    let link = registry::parse_link("nclr://mods/touch-controls?version=1.2.3%2Bios").unwrap();
    assert_eq!(link.id, "touch-controls");
    assert_eq!(link.version.as_deref(), Some("1.2.3+ios"));
    for url in [
        "nclr://mods/touch-controls?url=https://example.org/a.hmod",
        "nclr://mods/touch-controls?version=1.2.3&version=2.0.0",
        "nclr://mods/%2e%2e",
        "nclr://mods/touch-controls#x",
        "nclr://mods@somewhere/touch-controls",
    ] {
        assert!(registry::parse_link(url).is_none(), "{url}");
    }
}

fn install_command(op: &str, bytes: &[u8], stage: &Path, installed: Option<&str>) -> Command {
    serde_json::from_value(json!({
        "op": op, "id":"touch-controls", "version":"1.0.0", "sha256":hash(bytes),
        "staging":stage, "installed":installed,
    }))
    .unwrap()
}

#[test]
fn signed_relations_can_reference_local_mods_without_a_project_id() {
    let temp = tempfile::tempdir().unwrap();
    let config = settings(&temp);
    let stage = config.support.join("staging/example.part");
    let dependency = config.game_home.join(mod_list::DIR).join("local_mod");
    let mut client = Client::open(config).unwrap();
    let bytes = package::test_archive(CONTENT);
    let mut entry = project(CONTENT, &bytes);
    let mut relation = json!({
        "projectId": null, "internalId": "local_mod", "version": "^1", "side": "both",
        "kind": "optional",
    });
    entry["versions"][0]["dependencies"] = json!([relation]);
    client.accept(snapshot(1, vec![entry.clone()], vec![])).unwrap();
    client.execute(Command::Inventory).unwrap();
    let plan = || install_command("plan", &bytes, &stage, None);
    client.execute(plan()).unwrap();

    relation["kind"] = json!("required");
    entry["versions"][0]["dependencies"] = json!([relation]);
    client.accept(snapshot(2, vec![entry.clone()], vec![])).unwrap();
    assert!(client.execute(plan()).unwrap_err().contains("required mod local_mod"));

    fs::create_dir_all(&dependency).unwrap();
    fs::write(
        dependency.join(manifest::MANIFEST),
        CONTENT.replace("touch_controller", "local_mod"),
    ).unwrap();
    let mut mods = mod_list::ModList::default();
    mods.enabled.insert("local_mod".into());
    mods.save(&client.settings.game_home);
    client.execute(Command::Inventory).unwrap();
    client.execute(plan()).unwrap();

    let mut revoked = revocation();
    revoked["projectId"] = json!("delisted-local-mod");
    revoked["internalId"] = json!("local_mod");
    client.accept(snapshot(3, vec![entry.clone()], vec![revoked.clone()])).unwrap();
    assert!(client.execute(plan()).unwrap_err().contains("required mod local_mod"));

    relation["kind"] = json!("incompatible");
    entry["versions"][0]["dependencies"] = json!([]);
    entry["versions"][0]["conflicts"] = json!([relation]);
    client.accept(snapshot(4, vec![entry.clone()], vec![revoked.clone()])).unwrap();
    assert!(client.execute(plan()).unwrap_err().contains("incompatible mod local_mod"));

    entry["versions"][0]["conflicts"][0]["internalId"] = Value::Null;
    client.accept(snapshot(5, vec![entry], vec![revoked])).unwrap();
    let current = client.snapshot.as_ref().unwrap();
    assert!(current.projects.is_empty());
    assert!(current.quarantined.iter().any(|q| q.reason.contains("relation")));
}

#[test]
fn installation_requires_fresh_selection_and_hash_and_recognizes_revocation() {
    let temp = tempfile::tempdir().unwrap();
    let config = settings(&temp);
    let stage = config.support.join("staging/example.part");
    let dest = config.game_home.join("horizon-mods/touch_controller.hmod");
    let mut client = Client::open(config).unwrap();
    let bytes = package::test_archive(CONTENT);
    let entry = project(CONTENT, &bytes);
    client
        .accept(snapshot(1, vec![entry.clone()], vec![]))
        .unwrap();
    client.execute(Command::Inventory).unwrap();
    assert_eq!(
        client.view("触控", Some("utility"), true, 0)["projects"][0]["id"],
        "touch-controls"
    );

    let mut tampered = bytes.clone();
    tampered[10] ^= 0x22;
    fs::write(&stage, &tampered).unwrap();
    assert!(
        client
            .execute(install_command("install", &bytes, &stage, None))
            .unwrap_err()
            .contains("SHA-256")
    );
    assert!(!dest.exists());

    fs::write(&stage, &bytes).unwrap();
    client.execute(Command::Root).unwrap();
    assert!(
        client
            .execute(install_command("install", &bytes, &stage, None))
            .unwrap_err()
            .contains("Refresh")
    );
    assert!(!dest.exists());

    client
        .accept(snapshot(2, vec![entry.clone()], vec![]))
        .unwrap();
    assert_eq!(
        client
            .execute(install_command("install", &bytes, &stage, None))
            .unwrap()["enabled"],
        false
    );
    assert_eq!(fs::read(&dest).unwrap(), bytes);
    assert_eq!(
        client.project("touch-controls").unwrap()["installed"],
        "1.0.0"
    );

    client
        .accept(snapshot(3, vec![entry], vec![revocation()]))
        .unwrap();
    assert_eq!(client.warnings()[0]["reason"], "Test revocation");
    assert!(
        client
            .execute(install_command("install", &bytes, &stage, Some("1.0.0")))
            .unwrap_err()
            .contains("revoked")
    );
    assert_eq!(fs::read(&dest).unwrap(), bytes);
}

#[test]
fn installs_releases_with_different_target_versions_and_flags_local_rows() {
    let temp = tempfile::tempdir().unwrap();
    let config = settings(&temp);
    let stage = config.support.join("staging/example.part");
    let mut client = Client::open(config).unwrap();
    let old_api = CONTENT.replace("api='0.2'", "api='0.1'");
    let bytes = package::test_archive(&old_api);
    let mut entry = project(&old_api, &bytes);
    entry["versions"][0]["gameVersions"] = json!(["1.21.1"]);
    entry["versions"][0]["nclrVersions"] = json!(["99.0.0"]);
    client.accept(snapshot(1, vec![entry], vec![])).unwrap();
    fs::write(&stage, &bytes).unwrap();
    client.execute(Command::Inventory).unwrap();
    let detail = client.project("touch-controls").unwrap();
    assert_eq!(detail["versions"][0]["versionMismatch"], true);
    assert_eq!(detail["versions"][0]["supportedDevice"], true);
    assert_eq!(detail["versions"][0]["available"], true);
    client.execute(install_command("plan", &bytes, &stage, None)).unwrap();
    client.execute(install_command("verifyDownload", &bytes, &stage, None)).unwrap();
    client.execute(install_command("install", &bytes, &stage, None)).unwrap();
    let inventory = client.execute(Command::Inventory).unwrap();
    assert_eq!(inventory["versionMismatches"], json!(["touch_controller.hmod"]));
    assert_eq!(inventory["versionMismatchIds"], json!(["touch_controller"]));
}

#[test]
fn refuses_incompatible_platform_and_preserves_unmanaged_destination() {
    let temp = tempfile::tempdir().unwrap();
    let config = settings(&temp);
    let stage = config.support.join("staging/example.part");
    let dest = config.game_home.join("horizon-mods/touch_controller.hmod");
    let mut client = Client::open(config).unwrap();
    let bytes = package::test_archive(CONTENT);
    let mut entry = project(CONTENT, &bytes);
    entry["versions"][0]["platforms"] = json!(["macos"]);
    client
        .accept(snapshot(1, vec![entry.clone()], vec![]))
        .unwrap();
    fs::write(&stage, &bytes).unwrap();
    assert!(
        client
            .execute(install_command("install", &bytes, &stage, None))
            .unwrap_err()
            .contains("incompatible")
    );

    entry["versions"][0]["platforms"] = json!(["ios"]);
    client.accept(snapshot(2, vec![entry], vec![])).unwrap();
    fs::create_dir_all(dest.parent().unwrap()).unwrap();
    fs::write(&dest, b"some other local file").unwrap();
    assert!(
        client
            .execute(install_command("install", &bytes, &stage, None))
            .is_err()
    );
    assert_eq!(fs::read(&dest).unwrap(), b"some other local file");
}

#[test]
fn package_id_must_match_even_when_the_bytes_are_signed() {
    let temp = tempfile::tempdir().unwrap();
    let config = settings(&temp);
    let stage = config.support.join("staging/example.part");
    let mut client = Client::open(config).unwrap();
    let bytes = package::test_archive(CONTENT);
    let mut entry = project(CONTENT, &bytes);
    entry["internalId"] = json!("some_unrelated_mod");
    client.accept(snapshot(1, vec![entry], vec![])).unwrap();
    fs::write(&stage, &bytes).unwrap();
    assert!(
        client
            .execute(install_command("install", &bytes, &stage, None))
            .unwrap_err()
            .contains("manifest")
    );
}

#[test]
#[ignore = "requires NCLR_COMMUNITY_TEST_HMOD pointing to a locally built WASM smoke fixture"]
fn real_wasm_smoke_fixture_is_verified_and_installed_by_the_horizon_package_reader() {
    let raw_path =
        std::env::var_os("NCLR_COMMUNITY_TEST_HMOD").expect("set the smoke package path");
    let path = Path::new(&raw_path);
    let bytes = fs::read(path).unwrap();
    let manifest = horizon_mod_package::Package::entry(path, manifest::MANIFEST, 1 << 20)
        .unwrap()
        .unwrap();
    let manifest = String::from_utf8(manifest).unwrap();
    let metadata = manifest::Manifest::parse(&manifest).unwrap();
    assert_eq!(metadata.id, "wasm_smoke");
    assert!(metadata.wasm.is_some());

    let temp = tempfile::tempdir().unwrap();
    let config = settings(&temp);
    let stage = config.support.join("staging/smoke.part");
    let dest = config.game_home.join("horizon-mods/wasm_smoke.hmod");
    let mut client = Client::open(config).unwrap();
    client
        .accept(snapshot(1, vec![project(&manifest, &bytes)], vec![]))
        .unwrap();
    fs::write(&stage, &bytes).unwrap();
    client
        .execute(Command::Install {
            id: "touch-controls".into(),
            version: metadata.version,
            sha256: hash(&bytes),
            installed: None,
            staging: stage,
        })
        .unwrap();
    assert_eq!(fs::read(dest).unwrap(), bytes);
}

#[test]
fn rejects_archive_traversal_even_for_signed_bytes() {
    use std::io::{Cursor, Write};
    let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default();
    archive.start_file("horizon-mod.toml", opts).unwrap();
    archive.write_all(CONTENT.as_bytes()).unwrap();
    archive.start_file("aa/evil", opts).unwrap();
    archive.write_all(b"test payload").unwrap();
    let mut bytes = archive.finish().unwrap().into_inner();
    let offsets: Vec<_> = bytes
        .windows(7)
        .enumerate()
        .filter_map(|(offset, part)| (part == b"aa/evil").then_some(offset))
        .collect();
    assert_eq!(offsets.len(), 2);
    for offset in offsets {
        bytes[offset..offset + 7].copy_from_slice(b"../evil");
    }
    let temp = tempfile::tempdir().unwrap();
    let config = settings(&temp);
    let stage = config.support.join("staging/example.part");
    let dest = config.game_home.join("horizon-mods/touch_controller.hmod");
    let mut client = Client::open(config).unwrap();
    client
        .accept(snapshot(1, vec![project(CONTENT, &bytes)], vec![]))
        .unwrap();
    fs::write(&stage, &bytes).unwrap();
    let refusal = client
        .execute(install_command("install", &bytes, &stage, None))
        .unwrap_err();
    assert!(refusal.contains("unsafe"), "{refusal}");
    assert!(!dest.exists());
}

#[test]
fn resource_archive_validation_accepts_safe_paths_and_rejects_traversal() {
    use std::io::{Cursor, Write};

    let options = zip::write::SimpleFileOptions::default();
    let mut safe = zip::ZipWriter::new(Cursor::new(Vec::new()));
    safe.start_file("assets/minecraft/pack.png", options)
        .unwrap();
    safe.write_all(b"texture bytes").unwrap();
    let safe = safe.finish().unwrap().into_inner();

    let mut unsafe_zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    unsafe_zip.start_file("assets/evil", options).unwrap();
    unsafe_zip.write_all(b"outside").unwrap();
    let mut unsafe_zip = unsafe_zip.finish().unwrap().into_inner();
    let offsets: Vec<_> = unsafe_zip
        .windows(11)
        .enumerate()
        .filter_map(|(offset, part)| (part == b"assets/evil").then_some(offset))
        .collect();
    assert_eq!(offsets.len(), 2);
    for offset in offsets {
        unsafe_zip[offset..offset + 11].copy_from_slice(b"../evil    ");
    }

    let temp = tempfile::tempdir().unwrap();
    let safe_path = temp.path().join("safe.zip");
    let unsafe_path = temp.path().join("unsafe.zip");
    fs::write(&safe_path, safe).unwrap();
    fs::write(&unsafe_path, unsafe_zip).unwrap();
    package::validate_resource_archive(&safe_path).unwrap();
    assert!(package::validate_resource_archive(&unsafe_path).is_err());
}

#[test]
#[ignore = "requires NCLR_COMMUNITY_PRODUCER_INDEX from the Registry's index producer"]
fn registry_producer_interoperates_with_the_launcher_ffi() {
    let root = std::env::var_os("NCLR_COMMUNITY_PRODUCER_INDEX")
        .or_else(|| std::env::var_os("NCLR_COMMUNITY_TEST_INDEX"))
        .expect("set the generated index path");
    let root = Path::new(&root);
    let fixture_files = |name| fs::read_to_string(root.join(name)).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let settings = settings(&temp);
    let json = CString::new(
        json!({
            "support": settings.support, "gameHome": settings.game_home,
            "publicKey": fixture_files("public-key.txt").trim(), "wasmStandardLibrary": true,
            "platform": "ios"
        })
        .to_string(),
    )
    .unwrap();
    let mut error = ptr::null_mut();
    let client = unsafe { nclr_community_open(json.as_ptr(), &mut error) };
    assert!(error.is_null() && !client.is_null());
    let call = |command: Value| {
        let request = CString::new(command.to_string()).unwrap();
        let result = unsafe { nclr_community_call(client, request.as_ptr()) };
        let response: Value = serde_json::from_str(unsafe { utf8(result) }.unwrap()).unwrap();
        unsafe { nclr_community_free(result) };
        assert!(response.get("error").is_none(), "{response}");
        response["value"].clone()
    };
    let root_json = fixture_files("root.json");
    let targets = call(json!({"op":"targets", "envelope":root_json}));
    assert_eq!(
        targets["catalog"]["url"],
        "https://nclauncher.top/api/v1/registry/snapshots/17/catalog.json"
    );
    call(json!({
        "op":"accept", "envelope":root_json,
        "catalog":fixture_files("snapshots/17/catalog.json"),
        "revocations":fixture_files("snapshots/17/revocations.json"),
    }));
    let view = call(json!({"op":"view", "query":"测试", "compatibleOnly":true, "page":0}));
    assert_eq!(view["revision"], 17);
    assert_eq!(view["projects"][0]["id"], "sample");
    let detail = call(json!({"op":"project", "id":"sample"}));
    assert_eq!(detail["versions"][0]["compatible"], true);
    unsafe {
        drop(Box::from_raw(client));
    }
}

#[test]
fn verified_update_replaces_the_existing_file_and_preserves_enablement() {
    let temp = tempfile::tempdir().unwrap();
    let settings = settings(&temp);
    let stage = settings.support.join("staging/example.part");
    let game = settings.game_home.clone();
    let target = game.join("horizon-mods/touch_controller.hmod");
    let mut client = Client::open(settings).unwrap();
    let original = package::test_archive(CONTENT);
    let mut project_v1 = project(CONTENT, &original);
    client
        .accept(snapshot(1, vec![project_v1.clone()], vec![]))
        .unwrap();
    fs::write(&stage, &original).unwrap();
    client
        .execute(install_command("install", &original, &stage, None))
        .unwrap();
    fs::write(game.join(mod_list::FILE), "mod.touch_controller:true\n").unwrap();

    let manifest = CONTENT.replace("1.0.0", "1.1.0");
    let updated = package::test_archive(&manifest);
    let project_v2 = project(&manifest, &updated);
    let mut release = project_v2["versions"][0].clone();
    release["file"]["id"] = json!("touch-test-v2");
    release["file"]["url"] = json!("https://nclauncher.top/files/touch-test-v2");
    project_v1["versions"].as_array_mut().unwrap().push(release);
    client
        .accept(snapshot(2, vec![project_v1], vec![]))
        .unwrap();
    client.execute(Command::Inventory).unwrap();
    assert_eq!(
        client.view("", None, true, 0)["projects"][0]["update"],
        "1.1.0"
    );

    fs::write(&stage, &updated).unwrap();
    let stale = client.execute(Command::Install {
        id: "touch-controls".into(),
        version: "1.1.0".into(),
        sha256: hash(&updated),
        installed: None,
        staging: stage.clone(),
    });
    assert!(stale.unwrap_err().contains("installed version changed"));
    assert_eq!(fs::read(&target).unwrap(), original);
    let result = client
        .execute(Command::Install {
            id: "touch-controls".into(),
            version: "1.1.0".into(),
            sha256: hash(&updated),
            installed: Some("1.0.0".into()),
            staging: stage,
        })
        .unwrap();
    assert_eq!(result["enabled"], true);
    assert_eq!(fs::read(target).unwrap(), updated);
    assert_eq!(
        fs::read_to_string(game.join(mod_list::FILE)).unwrap(),
        "mod.touch_controller:true\n"
    );
}

#[test]
fn java_mod_directory_matches_engine_discovery() {
    use mod_list::JavaProfile::{V1_21_1, V26_3};
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let normal = home.join(mod_list::DIR);
    let previous = home.join(mod_list::JAVA_DIR);
    let mut packages = Vec::new();
    for profile in [V26_3, V1_21_1] {
        let dir = profile.directory(home);
        fs::create_dir_all(&dir).unwrap();
        let suffix = if profile == V26_3 { "" } else { " (1.21.1)" };
        let bytes = package::test_archive(&format!(
            "{}description='Imported from a Fabric JAR for Java Native Server{suffix}'\n",
            CONTENT.replace("touch_controller", "fabric_test")
        ));
        let jar = dir.join("renamed.hmod");
        fs::write(&jar, &bytes).unwrap();
        fs::write(dir.join("unrelated.hmod"), package::test_archive(CONTENT)).unwrap();
        fs::write(dir.join("old.hmod.bak"), bytes).unwrap();
        fs::write(dir.join(mod_list::FILE), format!("mod.fabric_test:{}\n", profile == V26_3)).unwrap();
        packages.push(jar);
    }
    let check = |profile, mut expected: Vec<std::path::PathBuf>| {
        mod_list::set_java_native_profile(profile);
        expected.sort();
        let inventory = package::Inventory::scan(home).unwrap();
        assert_eq!(inventory.enabled.contains("fabric_test"), profile == Some(V26_3));
        let mut paths: Vec<_> = inventory.items.into_iter().map(|item| item.path).collect();
        paths.sort();
        assert_eq!(paths, expected);
        assert_eq!(horizon_mod_package::find(&normal), expected);
    };
    check(None, vec![]);
    check(Some(V26_3), vec![packages[0].clone()]);
    check(Some(V1_21_1), vec![packages[1].clone()]);
    fs::create_dir(&normal).unwrap();
    let regular = normal.join("renamed.hmod");
    fs::write(&regular, package::test_archive(CONTENT)).unwrap();
    let legacy = normal.join("legacy.hmod");
    fs::rename(&packages[0], &legacy).unwrap();
    check(Some(V26_3), vec![regular.clone(), legacy.clone()]);
    check(Some(V1_21_1), vec![regular.clone(), packages[1].clone()]);
    let unmoved = previous.join("legacy.hmod");
    fs::rename(legacy, &unmoved).unwrap();
    check(Some(V26_3), vec![regular.clone(), unmoved]);
    check(Some(V1_21_1), vec![regular.clone(), packages[1].clone()]);
    check(None, vec![regular]);
}
