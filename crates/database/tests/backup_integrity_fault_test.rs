use std::fs;
use std::sync::Arc;
use tempfile::tempdir;

use looma_core::error::LoomaError;
use looma_core::models::*;
use looma_core::LoomaCore;
use looma_database::LoomaDb;

#[test]
fn test_backup_integrity_and_fault_injection() {
    let vault_dir = tempdir().unwrap();
    let db = Arc::new(LoomaDb::open(vault_dir.path()).unwrap());
    let core = LoomaCore::new(db.clone());

    // 1. Populate rich vault data
    let work = core
        .create_work("author", "Elden Ring", WorkType::Game, RecordStatus::Completed, None, None)
        .unwrap();

    let exp = ExperienceEntry::new(&work.id, experience_events::COMPLETED)
        .with_title("Elden Ring 100% Achievement")
        .with_occurred_day(2026, 2, 25);
    let recorded_exp = core.record_experience("author", &exp, &[], None).unwrap();

    let root = core
        .create_source_root("author", "Steam Games", "D:/SteamLibrary")
        .unwrap();

    core.add_suppression(&root.id, "common/temp.log", Some("Ignore log")).unwrap();

    // 2. Export backup
    let export_dir = tempdir().unwrap();
    let backup_res = core.export_backup("author", export_dir.path()).unwrap();
    let backup_path = std::path::PathBuf::from(&backup_res.backup_path);

    // Verify manifest schema_version is 5 (all 5 migrations applied)
    assert_eq!(backup_res.manifest.schema_version, 5);
    assert!(backup_res.manifest.checksums.contains_key("vault_dump.json"));

    // 3. Fault Injection 1: Tamper with vault_dump.json content
    let dump_file = backup_path.join("vault_dump.json");
    let mut dump_bytes = fs::read(&dump_file).unwrap();
    // Invert one byte in the middle of dump
    let mid = dump_bytes.len() / 2;
    dump_bytes[mid] ^= 0xFF;

    let tampered_dir = tempdir().unwrap();
    let tampered_backup = tampered_dir.path().join("corrupted_backup");
    fs::create_dir_all(&tampered_backup).unwrap();
    fs::copy(backup_path.join("manifest.json"), tampered_backup.join("manifest.json")).unwrap();
    fs::write(tampered_backup.join("vault_dump.json"), &dump_bytes).unwrap();

    let fresh_vault_dir = tempdir().unwrap();
    let fresh_db = Arc::new(LoomaDb::open(fresh_vault_dir.path()).unwrap());
    let fresh_core = LoomaCore::new(fresh_db);

    let restore_err = fresh_core.restore_backup("tester", &tampered_backup);
    assert!(
        restore_err.is_err(),
        "Restoring tampered vault_dump.json must be rejected by checksum verification!"
    );
    match restore_err.err().unwrap() {
        LoomaError::Validation(msg) => {
            assert!(msg.contains("checksum mismatch"), "Error message was: {msg}");
        }
        other => panic!("Expected Validation error, got: {other:?}"),
    }

    // 4. Fault Injection 2: Missing manifest.json
    let empty_backup_dir = tempdir().unwrap();
    let missing_err = fresh_core.restore_backup("tester", empty_backup_dir.path());
    assert!(missing_err.is_err());
    match missing_err.err().unwrap() {
        LoomaError::Validation(msg) => assert!(msg.contains("manifest.json is required")),
        other => panic!("Expected Validation error for missing manifest, got: {other:?}"),
    }

    // Fault Injection 3: Missing vault_dump.json with manifest present
    let missing_dump_dir = tempdir().unwrap();
    fs::copy(backup_path.join("manifest.json"), missing_dump_dir.path().join("manifest.json")).unwrap();
    let missing_dump_err = fresh_core.restore_backup("tester", missing_dump_dir.path());
    assert!(missing_dump_err.is_err());
    match missing_dump_err.err().unwrap() {
        LoomaError::Vault(msg) => assert!(msg.contains("vault_dump.json not found")),
        other => panic!("Expected Vault error for missing vault_dump.json, got: {other:?}"),
    }

    // 5. Restore original valid backup into fresh vault
    let restore_res = fresh_core.restore_backup("tester", &backup_path).expect("Valid backup must restore cleanly");
    assert_eq!(restore_res.restored_entities, 1);
    assert_eq!(restore_res.restored_experiences, 1);
    assert_eq!(restore_res.restored_source_roots, 1);
    assert_eq!(restore_res.restored_asset_suppressions, 1);

    // Verify restored records are intact
    let restored_work = fresh_core.get_work_summary(&work.id).unwrap().expect("Work must be restored");
    assert_eq!(restored_work.entity.title, "Elden Ring");

    let restored_exp = fresh_core.get_experience(&recorded_exp.id).unwrap().expect("Experience must be restored");
    assert_eq!(restored_exp.title.as_deref(), Some("Elden Ring 100% Achievement"));
    assert_eq!(restored_exp.occurred_precision, "day");
    assert_eq!(restored_exp.occurred_value.as_deref(), Some("2026-02-25"));

    let restored_roots = fresh_core.list_source_roots().unwrap();
    assert_eq!(restored_roots.len(), 1);
    assert_eq!(restored_roots[0].id, root.id);

    let is_sup = fresh_core.is_asset_suppressed(&root.id, "common/temp.log").unwrap();
    assert!(is_sup, "Suppression must be preserved upon restore");

    // 6. Fault Injection 4: Atomic Rollback on Mid-Restore Failure
    // Target database initially has a pre-existing record:
    let rollback_vault_dir = tempdir().unwrap();
    let rollback_db = Arc::new(LoomaDb::open(rollback_vault_dir.path()).unwrap());
    let rollback_core = LoomaCore::new(rollback_db.clone());
    let initial_work = rollback_core
        .create_work("author", "Initial Unrelated Game", WorkType::Game, RecordStatus::Completed, None, None)
        .unwrap();

    // Prepare a malicious/corrupted backup where entities succeed but experiences fail (e.g. invalid foreign key or precision)
    let bad_dump_dir = tempdir().unwrap();
    let mut bad_dump: VaultExportDump = serde_json::from_slice(&fs::read(&dump_file).unwrap()).unwrap();
    // Add a new entity that would succeed if inserted first:
    let new_entity = Entity {
        id: "ent_should_not_exist".to_string(),
        entity_type: "game".to_string(),
        title: "Ghost Game Should Be Rolled Back".to_string(),
        description: None,
        properties: serde_json::json!({}),
        created_at: chrono::Utc::now(),
        updated_at: chrono::Utc::now(),
    };
    bad_dump.entities.push(new_entity);

    // Inject an invalid experience entry that violates check constraint (invalid precision enum)
    let bad_exp = ExperienceEntry {
        id: "exp_bad_fk".to_string(),
        subject_type: "work".to_string(),
        subject_id: "non_existent_subject_id_123456".to_string(),
        event_type: "completed".to_string(),
        title: Some("Invalid FK Experience".to_string()),
        note: None,
        occurred_value: None,
        occurred_precision: "invalid_precision_enum".to_string(), // Violates CHECK constraint in schema!
        context_json: serde_json::json!({}),
        visibility: "public".to_string(),
        created_at: chrono::Utc::now(),
        updated_at: chrono::Utc::now(),
    };
    bad_dump.experiences.push(bad_exp);

    let bad_dump_bytes = serde_json::to_vec_pretty(&bad_dump).unwrap();
    use sha2::{Sha256, Digest};
    let mut hasher = Sha256::new();
    hasher.update(&bad_dump_bytes);
    let bad_dump_hash = format!("{:x}", hasher.finalize());

    let mut bad_manifest = backup_res.manifest.clone();
    bad_manifest.checksums.insert("vault_dump.json".to_string(), bad_dump_hash);

    fs::write(bad_dump_dir.path().join("vault_dump.json"), &bad_dump_bytes).unwrap();
    fs::write(bad_dump_dir.path().join("manifest.json"), serde_json::to_string_pretty(&bad_manifest).unwrap()).unwrap();

    // Attempt restore: MUST FAIL
    let failed_restore = rollback_core.restore_backup("tester", bad_dump_dir.path());
    assert!(failed_restore.is_err(), "Restore with invalid experience constraint must fail");

    // CRITICAL ATOMICITY CHECK:
    // 1. Initial work must STILL exist untouched:
    let check_initial = rollback_core.get_work_summary(&initial_work.id).unwrap();
    assert!(check_initial.is_some(), "Pre-existing initial record must remain intact");

    // 2. Entity that appeared before the failure in the dump MUST NOT exist (it was rolled back!):
    let check_ghost = rollback_core.get_work_summary("ent_should_not_exist").unwrap();
    assert!(check_ghost.is_none(), "Atomic rollback verification failed: ghost entity was committed despite restore failure!");

    // 3. Total entity count in DB must be exactly 1:
    let all_entities = rollback_core.list_works(None, None).unwrap();
    assert_eq!(all_entities.len(), 1, "Database was polluted with partial restore data!");
}

#[test]
fn test_full_backup_preserves_collections_achievements_covers_and_saves() {
    let vault_dir = tempdir().unwrap();
    let db = Arc::new(LoomaDb::open(vault_dir.path()).unwrap());
    let core = LoomaCore::new(db.clone());

    // 1. Create a game work with persisted unlocked achievements, steam_appid, and bound local save
    let work = core
        .create_work(
            "author",
            "Offline Backup Test Game",
            WorkType::Game,
            RecordStatus::InProgress,
            None,
            None,
        )
        .unwrap();

    let save_dir = tempdir().unwrap();
    let save_file = save_dir.path().join("ER0000.sl2");
    let save_bytes = b"OFFLINE_SAVE_SNAPSHOT_PAYLOAD_V1";
    fs::write(&save_file, save_bytes).unwrap();

    let game_meta = GameSpecificMeta {
        platform: Some(vec!["PC".to_string()]),
        steam_appid: Some("9999999".to_string()),
        save_path: Some(save_file.to_string_lossy().to_string()),
        unlocked_achievements: vec![PersistedAchievementUnlock {
            api_name: "ACH_FIRST_WIN".to_string(),
            unlock_time: Some(1700000123),
            source: "RUNE".to_string(),
        }],
        ..Default::default()
    };
    core.update_work_type_metadata(
        "author",
        &work.id,
        Some(TypeSpecificMetadata::Game(game_meta)),
    )
    .unwrap();

    // 2. Write a cached Steam achievement schema JSON under .looma/cache/steam_achievements
    let cache_dir = core.steam_achievement_cache_dir().unwrap();
    fs::create_dir_all(&cache_dir).unwrap();
    let schema = looma_core::pc_offline::SteamAchievementSchema {
        appid: "9999999".to_string(),
        game_name: Some("Offline Backup Test Game".to_string()),
        total_count: 2,
        achievements: vec![
            looma_core::pc_offline::SteamAchievementMeta {
                api_name: "ACH_FIRST_WIN".to_string(),
                name: "First Victory".to_string(),
                description: "Win your first battle".to_string(),
                icon_url: Some("https://example.invalid/icon1.jpg".to_string()),
                hidden: false,
            },
            looma_core::pc_offline::SteamAchievementMeta {
                api_name: "ACH_SECOND_BOSS".to_string(),
                name: "Boss Slayer".to_string(),
                description: "Defeat the final boss".to_string(),
                icon_url: None,
                hidden: false,
            },
        ],
        fetched_at: 1700000000,
    };
    fs::write(
        cache_dir.join("9999999.json"),
        serde_json::to_vec_pretty(&schema).unwrap(),
    )
    .unwrap();

    // 3. Attach a managed cover image (stored as relative .looma/media/covers/<sha>.png)
    let mut imgbuf = image::RgbImage::new(32, 48);
    for (_, _, px) in imgbuf.enumerate_pixels_mut() {
        *px = image::Rgb([32, 168, 120]);
    }
    let mut png_bytes = Vec::new();
    image::DynamicImage::ImageRgb8(imgbuf)
        .write_to(&mut std::io::Cursor::new(&mut png_bytes), image::ImageFormat::Png)
        .unwrap();
    core.set_work_cover_from_bytes("author", &work.id, &png_bytes, true, Some("steam"))
        .unwrap();

    // 4. Create a collection and add the game work
    let now = chrono::Utc::now();
    let coll = Collection {
        id: "col_test_fav".to_string(),
        title: "PC Favorites".to_string(),
        description: Some("Core offline collection".to_string()),
        query: None,
        metadata: serde_json::json!({}),
        created_at: now,
        updated_at: now,
    };
    core.create_collection("author", &coll).unwrap();
    core.add_item_to_collection("author", &coll.id, &work.id, "work")
        .unwrap();

    // 5. Verify doctor_inspect resolves managed relative cover path without false missing alert
    let src_doctor = core.doctor_inspect().unwrap();
    assert!(
        src_doctor.missing_assets.is_empty(),
        "Managed relative cover asset must not be flagged missing: {:?}",
        src_doctor.missing_assets
    );
    assert_eq!(src_doctor.active_assets, src_doctor.total_assets);

    // 6. Export full backup
    let export_dir = tempdir().unwrap();
    let backup_res = core.export_backup("author", export_dir.path()).unwrap();
    let backup_path = std::path::PathBuf::from(&backup_res.backup_path);

    assert!(backup_path.join("vault.db").is_file(), "Raw vault.db snapshot must be included");
    assert!(backup_res.manifest.checksums.contains_key("vault.db"));
    assert_eq!(backup_res.manifest.collection_items_count, 1);
    assert_eq!(backup_res.manifest.covers_count, 1);
    assert_eq!(backup_res.manifest.achievement_schemas_count, 1);
    assert_eq!(backup_res.manifest.saves_count, 1);
    assert!(backup_path.join("cache").join("steam_achievements").join("9999999.json").is_file());
    assert!(backup_path.join("saves").join(&work.id).join("ER0000.sl2").is_file());

    // 7. Restore into a clean target Vault (simulating PC migration without external emulator dirs)
    let target_dir = tempdir().unwrap();
    let target_db = Arc::new(LoomaDb::open(target_dir.path()).unwrap());
    let target_core = LoomaCore::new(target_db);

    let restore_res = target_core.restore_backup("restorer", &backup_path).unwrap();
    assert_eq!(restore_res.restored_collections, 1);
    assert_eq!(restore_res.restored_collection_items, 1);
    assert_eq!(restore_res.restored_covers, 1);
    assert_eq!(restore_res.restored_achievement_schemas, 1);

    // Collection items preserved
    let restored_items = target_core.list_collection_items(&coll.id).unwrap();
    assert_eq!(restored_items.len(), 1);
    assert_eq!(restored_items[0].item_id, work.id);

    // Persisted Achievement Wall works completely offline in the new Vault
    let ach_status = target_core
        .get_work_achievements(&work.id, false)
        .unwrap()
        .expect("Achievement wall should resolve from persisted DB + restored schema");
    assert_eq!(ach_status.unlocked_count, 1);
    assert_eq!(ach_status.total_count, 2);
    let first_ach = ach_status
        .items
        .iter()
        .find(|i| i.api_name == "ACH_FIRST_WIN")
        .expect("ACH_FIRST_WIN should be present");
    assert!(first_ach.achieved);
    assert_eq!(first_ach.name, "First Victory");
    assert_eq!(first_ach.unlock_time, Some(1700000123));

    // Bound local save snapshot safely restored inside .looma/restored_saves
    let restored_save = target_dir
        .path()
        .join(".looma")
        .join("restored_saves")
        .join(&work.id)
        .join("ER0000.sl2");
    assert!(restored_save.is_file());
    assert_eq!(fs::read(restored_save).unwrap(), save_bytes);

    // Doctor check in restored Vault reports zero missing assets
    let dst_doctor = target_core.doctor_inspect().unwrap();
    assert!(
        dst_doctor.missing_assets.is_empty(),
        "Restored vault doctor check reported missing assets: {:?}",
        dst_doctor.missing_assets
    );
}
