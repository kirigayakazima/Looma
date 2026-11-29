use looma_core::models::*;
use looma_core::pc_offline::*;
use looma_core::LoomaCore;
use looma_database::LoomaDb;
use std::sync::Arc;
use tempfile::tempdir;

fn setup_test_core() -> (tempfile::TempDir, LoomaCore) {
    let dir = tempdir().unwrap();
    let db = Arc::new(LoomaDb::open(dir.path()).unwrap());
    let core = LoomaCore::new(db);
    (dir, core)
}

#[test]
fn test_switch_nx_single_profile_and_cjk_parsing() {
    let (_dir, core) = setup_test_core();

    let json_content = r#"{
        "exportTimestamp": 1700000000,
        "exportVersion": "1.4.0",
        "users": [
            {
                "id": "0123456789abcdef0123456789abcdef",
                "name": "主玩家",
                "titles": [
                    {
                        "id": "01007EF00011E000",
                        "name": "塞尔达传说 旷野之息",
                        "summary": {
                            "firstPlayed": 1500000000,
                            "lastPlayed": 1690000000,
                            "launches": 150,
                            "playtime": 306000
                        },
                        "events": []
                    },
                    {
                        "id": "0100000000010000",
                        "name": "Super Mario Odyssey",
                        "summary": {
                            "firstPlayed": 0,
                            "lastPlayed": 0,
                            "launches": 20,
                            "playtime": 72000
                        }
                    }
                ]
            }
        ]
    }"#;

    let preview = core.preview_switch_import(json_content, None).unwrap();

    assert_eq!(preview.profiles.len(), 1);
    assert_eq!(preview.selected_user_id, "0123456789abcdef0123456789abcdef");
    assert_eq!(preview.selected_user_name, "主玩家");
    assert_eq!(preview.total_games, 2);

    // Zelda check: normalized 16-hex, CJK title, 306000s = 85.0h
    let zelda = &preview.games[0];
    assert_eq!(zelda.external_id, "01007ef00011e000");
    assert_eq!(zelda.title_name, "塞尔达传说 旷野之息");
    assert_eq!(zelda.playtime_seconds, 306000);
    assert!((zelda.playtime_hours - 85.0).abs() < 0.001);
    assert_eq!(zelda.launches, Some(150));
    assert!(zelda.first_played_at.is_some());
    assert!(zelda.last_played_at.is_some());
    assert_eq!(zelda.match_status, SwitchGameMatchStatus::NewGame);

    // Mario check: zero first/lastPlayed maps to None (not epoch 1970!)
    let mario = &preview.games[1];
    assert_eq!(mario.external_id, "0100000000010000");
    assert_eq!(mario.title_name, "Super Mario Odyssey");
    assert_eq!(mario.first_played_at, None);
    assert_eq!(mario.last_played_at, None);
    assert_eq!(mario.playtime_seconds, 72000);
    assert!((mario.playtime_hours - 20.0).abs() < 0.001);
}

#[test]
fn test_switch_nx_multi_profile_selection() {
    let (_dir, core) = setup_test_core();

    let json_content = r#"{
        "exportTimestamp": 1700000000,
        "exportVersion": 2,
        "users": [
            {
                "id": "11111111111111111111111111111111",
                "name": "MainUser",
                "titles": [
                    {
                        "id": "0100000000010000",
                        "name": "Mario Odyssey",
                        "summary": { "playtime": 36000 }
                    }
                ]
            },
            {
                "id": "22222222222222222222222222222222",
                "name": "AltAccount",
                "titles": [
                    {
                        "id": "0100123000456000",
                        "name": "Pokemon Scarlet",
                        "summary": { "playtime": 18000 }
                    }
                ]
            }
        ]
    }"#;

    // 1. Default selection picks first user
    let p1 = core.preview_switch_import(json_content, None).unwrap();
    assert_eq!(p1.profiles.len(), 2);
    assert_eq!(p1.selected_user_id, "11111111111111111111111111111111");
    assert_eq!(p1.games.len(), 1);
    assert_eq!(p1.games[0].title_name, "Mario Odyssey");

    // 2. Explicit selection of AltAccount
    let p2 = core.preview_switch_import(json_content, Some("22222222222222222222222222222222")).unwrap();
    assert_eq!(p2.selected_user_id, "22222222222222222222222222222222");
    assert_eq!(p2.games.len(), 1);
    assert_eq!(p2.games[0].title_name, "Pokemon Scarlet");

    // 3. Non-existent profile fails gracefully
    let err = core.preview_switch_import(json_content, Some("nonexistent_id"));
    assert!(err.is_err());
}

#[test]
fn test_switch_nx_matching_and_warnings() {
    let (_dir, core) = setup_test_core();

    // Create an existing Work entity titled "Hollow Knight" with an alias
    let work = core.create_work(
        "test-actor",
        "Hollow Knight",
        WorkType::Game,
        RecordStatus::InProgress,
        None,
        Some("Metroidvania masterpiece".to_string()),
    ).unwrap();

    let json_v1 = r#"{
        "exportTimestamp": 1700000000,
        "exportVersion": "1.0",
        "users": [
            {
                "id": "0123456789abcdef0123456789abcdef",
                "name": "Player1",
                "titles": [
                    {
                        "id": "0100d07000536000",
                        "name": "Hollow Knight",
                        "summary": {
                            "playtime": 180000,
                            "launches": 50
                        }
                    }
                ]
            }
        ]
    }"#;

    // 1. Preview v1: should suggest matching existing Work "Hollow Knight"
    let p1 = core.preview_switch_import(json_v1, None).unwrap();
    assert_eq!(p1.games[0].match_status, SwitchGameMatchStatus::SuggestedMatch);
    assert_eq!(p1.games[0].matched_work_id, Some(work.id.clone()));
    assert_eq!(p1.games[0].matched_work_title, Some("Hollow Knight".to_string()));

    // Commit v1 import linked to the existing Work
    let decision_v1 = SwitchImportDecision {
        file_sha256: p1.file_sha256.clone(),
        selected_user_id: p1.selected_user_id.clone(),
        user_label: Some("Switch (OLED)".to_string()),
        source_exported_at: p1.export_timestamp,
        items: vec![
            SwitchImportItemDecision {
                external_id: p1.games[0].external_id.clone(),
                title_hint: p1.games[0].title_name.clone(),
                playtime_seconds: p1.games[0].playtime_seconds,
                launch_count: p1.games[0].launches,
                first_played_at: p1.games[0].first_played_at,
                last_played_at: p1.games[0].last_played_at,
                action: SwitchImportAction::LinkExistingWork { work_id: work.id.clone() },
            }
        ],
    };
    let outcome_v1 = core.commit_switch_import("test-actor", &decision_v1).unwrap();
    assert_eq!(outcome_v1.imported_records, 1);
    assert_eq!(outcome_v1.created_works, 0);

    // 2. Duplicate snapshot preview: same file -> ExactMapped + is_duplicate_snapshot = true
    let p_dup = core.preview_switch_import(json_v1, None).unwrap();
    assert_eq!(p_dup.games[0].match_status, SwitchGameMatchStatus::ExactMapped);
    assert!(p_dup.games[0].is_duplicate_snapshot);

    // 3. Playtime decreased warning (e.g. system reset from 50h down to 2h)
    let json_decreased = r#"{
        "exportTimestamp": 1700010000,
        "users": [
            {
                "id": "0123456789abcdef0123456789abcdef",
                "name": "Player1",
                "titles": [
                    {
                        "id": "0100d07000536000",
                        "name": "Hollow Knight",
                        "summary": {
                            "playtime": 7200,
                            "launches": 5
                        }
                    }
                ]
            }
        ]
    }"#;
    let p_dec = core.preview_switch_import(json_decreased, None).unwrap();
    let game_dec = &p_dec.games[0];
    assert_eq!(game_dec.match_status, SwitchGameMatchStatus::ExactMapped);
    assert!(game_dec.is_time_decreased);
    assert_eq!(game_dec.existing_peak_seconds, Some(180000));
    assert!(game_dec.warning.as_ref().unwrap().contains("较上次减少"));

    // Commit decreased import: peak_seen_seconds must remain 180000 (50h)!
    let decision_dec = SwitchImportDecision {
        file_sha256: p_dec.file_sha256.clone(),
        selected_user_id: p_dec.selected_user_id.clone(),
        user_label: Some("Switch (OLED)".to_string()),
        source_exported_at: p_dec.export_timestamp,
        items: vec![
            SwitchImportItemDecision {
                external_id: game_dec.external_id.clone(),
                title_hint: game_dec.title_name.clone(),
                playtime_seconds: game_dec.playtime_seconds,
                launch_count: game_dec.launches,
                first_played_at: game_dec.first_played_at,
                last_played_at: game_dec.last_played_at,
                action: SwitchImportAction::LinkExistingWork { work_id: work.id.clone() },
            }
        ],
    };
    let outcome_dec = core.commit_switch_import("test-actor", &decision_dec).unwrap();
    assert_eq!(outcome_dec.imported_records, 1);
    assert_eq!(outcome_dec.updated_records, 1);

    let record = core.get_game_activity("switch_nx", "0123456789abcdef0123456789abcdef", "0100d07000536000").unwrap().unwrap();
    assert_eq!(record.playtime_seconds, 7200); // latest current value is 2h
    assert_eq!(record.peak_seen_seconds, 180000); // peak preserved at 50h!
}

#[test]
fn test_switch_nx_lenient_fields_and_error_handling() {
    let (_dir, core) = setup_test_core();

    // 1. Bad JSON
    let err = core.preview_switch_import("{ not valid json", None);
    assert!(err.is_err());

    // 2. Empty users array
    let empty_users = r#"{ "exportTimestamp": 100, "users": [] }"#;
    let err_empty = core.preview_switch_import(empty_users, None);
    assert!(err_empty.is_err());

    // 3. Lenient floats and string representations
    let lenient_json = r#"{
        "exportTimestamp": "1700000000",
        "exportVersion": 1,
        "users": [
            {
                "id": "user123",
                "titles": [
                    {
                        "id": "0100abc000def000",
                        "summary": {
                            "playtime": 3600.0,
                            "launches": "10"
                        }
                    }
                ]
            }
        ]
    }"#;
    let preview = core.preview_switch_import(lenient_json, None).unwrap();
    assert_eq!(preview.games[0].playtime_seconds, 3600);
    assert_eq!(preview.games[0].launches, Some(10));
}

#[test]
fn test_switch_create_sets_platform_and_update_work_platforms() {
    let (_dir, core) = setup_test_core();

    let json_content = r#"{
        "exportTimestamp": 1700000000,
        "users": [
            {
                "id": "u_switch",
                "name": "Yuna",
                "titles": [
                    {
                        "id": "010013C00E930000",
                        "name": "空洞骑士：丝之歌",
                        "summary": {
                            "firstPlayed": 1784375672,
                            "lastPlayed": 1795839350,
                            "playtime": 9360,
                            "launches": 7
                        }
                    }
                ]
            }
        ]
    }"#;

    let preview = core.preview_switch_import(json_content, None).unwrap();
    let g = &preview.games[0];

    let decision = SwitchImportDecision {
        file_sha256: preview.file_sha256.clone(),
        selected_user_id: preview.selected_user_id.clone(),
        user_label: Some("Switch (Yuna)".to_string()),
        source_exported_at: preview.export_timestamp,
        items: vec![SwitchImportItemDecision {
            external_id: g.external_id.clone(),
            title_hint: g.title_name.clone(),
            playtime_seconds: g.playtime_seconds,
            launch_count: g.launches,
            first_played_at: g.first_played_at,
            last_played_at: g.last_played_at,
            action: SwitchImportAction::CreateNewWork {
                title: g.title_name.clone(),
            },
        }],
    };

    let outcome = core.commit_switch_import("test-actor", &decision).unwrap();
    assert_eq!(outcome.created_works, 1);
    assert_eq!(outcome.imported_records, 1);

    // Verify list_all_game_activities returns the imported record
    let all_acts = core.list_all_game_activities().unwrap();
    assert_eq!(all_acts.len(), 1);
    assert_eq!(all_acts[0].external_id, "010013c00e930000");
    assert_eq!(all_acts[0].playtime_seconds, 9360);

    let work_id = all_acts[0].work_id.clone();
    let created_work = core.get_entity(&work_id).unwrap().unwrap();
    let meta = created_work.as_work_metadata().unwrap();
    assert_eq!(
        meta.type_metadata,
        Some(TypeSpecificMetadata::Game(GameSpecificMeta {
            platform: Some(vec!["Switch".to_string()]),
            ..Default::default()
        }))
    );

    // Attach developer metadata and verify update_work_platforms preserves it while deduplicating
    core.update_work_type_metadata(
        "test-actor",
        &work_id,
        Some(TypeSpecificMetadata::Game(GameSpecificMeta {
            platform: Some(vec!["Switch".to_string()]),
            developer: Some("Team Cherry".to_string()),
            ..Default::default()
        })),
    )
    .unwrap();

    let updated = core
        .update_work_platforms(
            "test-actor",
            &work_id,
            vec![
                "PC".to_string(),
                "Switch".to_string(),
                "PS5".to_string(),
                "pc".to_string(),
                "   ".to_string(),
            ],
        )
        .unwrap();

    let updated_meta = updated.as_work_metadata().unwrap();
    assert_eq!(
        updated_meta.type_metadata,
        Some(TypeSpecificMetadata::Game(GameSpecificMeta {
            platform: Some(vec!["PC".to_string(), "Switch".to_string(), "PS5".to_string()]),
            developer: Some("Team Cherry".to_string()),
            publisher: None,
            engine: None,
            ..Default::default()
        }))
    );
}

#[test]
fn test_pc_offline_sync_config_and_launch_session() {
    let (_dir, core) = setup_test_core();

    let work = core
        .create_work(
            "test-actor",
            "艾尔登法环",
            WorkType::Game,
            RecordStatus::InProgress,
            None,
            None,
        )
        .unwrap();

    let configured = core
        .update_work_pc_config(
            "test-actor",
            &work.id,
            Some("1245620".to_string()),
            Some("D:\\Games\\EldenRing\\eldenring.exe".to_string()),
            Some("C:\\Saves\\ER0000.sl2".to_string()),
        )
        .unwrap();

    assert_eq!(
        configured.as_work_metadata().and_then(|m| m.type_metadata),
        Some(TypeSpecificMetadata::Game(GameSpecificMeta {
            steam_appid: Some("1245620".to_string()),
            executable_path: Some("D:\\Games\\EldenRing\\eldenring.exe".to_string()),
            save_path: Some("C:\\Saves\\ER0000.sl2".to_string()),
            ..Default::default()
        }))
    );

    let decision = PcOfflineSyncItemDecision {
        appid: "1245620".to_string(),
        title: "艾尔登法环".to_string(),
        playtime_seconds: 17153,
        save_path: Some("C:\\Saves\\ER0000.sl2".to_string()),
        save_summary: Some("FX · Lv.29".to_string()),
        unlocked_achievements: 2,
        total_achievements: Some(42),
        last_played_at: None,
        sources: vec!["CODEX".to_string(), "ER0000.sl2".to_string()],
        action: SwitchImportAction::LinkExistingWork {
            work_id: work.id.clone(),
        },
    };

    let outcome = core.commit_pc_offline_sync("test-actor", &[decision]).unwrap();
    assert_eq!(outcome.updated_works, 1);
    assert_eq!(outcome.synced_records, 2);
    assert_eq!(outcome.created_works, 0);
    assert_eq!(outcome.skipped, 0);

    let after_sync = core.get_entity(&work.id).unwrap().unwrap();
    let meta_after = after_sync.as_work_metadata().unwrap();
    let progress = meta_after.progress.unwrap();
    assert_eq!(progress.position, 2.0);
    assert_eq!(progress.total_positions, Some(42.0));
    assert_eq!(progress.unit.as_deref(), Some("成就"));

    let acts = core.list_game_activities_for_work(&work.id).unwrap();
    assert!(acts.iter().any(|a| a.provider == "pc_save" && a.playtime_seconds == 17153));
    assert!(acts.iter().any(|a| a.provider == "pc_emu"));

    let s1 = core
        .record_pc_launch_session("test-actor", &work.id, 1800)
        .unwrap();
    assert_eq!(s1.provider, "pc_local");
    assert_eq!(s1.playtime_seconds, 1800);
    assert_eq!(s1.launch_count, Some(1));

    let s2 = core
        .record_pc_launch_session("test-actor", &work.id, 600)
        .unwrap();
    assert_eq!(s2.playtime_seconds, 2400);
    assert_eq!(s2.launch_count, Some(2));
}

#[test]
fn test_same_platform_merge_and_cross_platform_isolation() {
    let (_dir, core) = setup_test_core();

    // 1. Create a PC work ("魔法少女的魔女审判" / manosaba_game) and a Switch work ("魔法少女的魔女审判")
    let pc_work = core
        .create_work("test-actor", "魔法少女的魔女审判", WorkType::Game, RecordStatus::InProgress, None, None)
        .unwrap();
    core.update_work_platforms("test-actor", &pc_work.id, vec!["PC".to_string()])
        .unwrap();

    // Switch preview must NOT match the PC-only work by title
    let switch_json = r#"{
        "exportTimestamp": 1700000000,
        "users": [
            {
                "id": "u_sw",
                "name": "Player",
                "titles": [
                    {
                        "id": "01006c5027060000",
                        "name": "魔法少女的魔女审判",
                        "summary": { "playtime": 2400, "launches": 2 }
                    },
                    {
                        "id": "010058500b3e0000",
                        "name": "Labyrinth of Refrain: Coven of Dusk",
                        "summary": { "playtime": 174, "launches": 1 }
                    },
                    {
                        "id": "010055f00b5f6000",
                        "name": "COVEN AND LABYRINTH OF REFRAIN (TC Ver.)",
                        "summary": { "playtime": 2580, "launches": 3 }
                    }
                ]
            }
        ]
    }"#;

    let preview = core.preview_switch_import(switch_json, None).unwrap();
    let witch_cand = preview
        .games
        .iter()
        .find(|g| g.external_id == "01006c5027060000")
        .unwrap();
    assert_eq!(witch_cand.match_status, SwitchGameMatchStatus::NewGame);
    assert_eq!(witch_cand.matched_work_id, None);

    // Import all 3 as Switch works
    let items: Vec<SwitchImportItemDecision> = preview
        .games
        .iter()
        .map(|g| SwitchImportItemDecision {
            external_id: g.external_id.clone(),
            title_hint: g.title_name.clone(),
            playtime_seconds: g.playtime_seconds,
            launch_count: g.launches,
            first_played_at: g.first_played_at,
            last_played_at: g.last_played_at,
            action: SwitchImportAction::CreateNewWork {
                title: g.title_name.clone(),
            },
        })
        .collect();
    core.commit_switch_import(
        "test-actor",
        &SwitchImportDecision {
            file_sha256: preview.file_sha256.clone(),
            selected_user_id: preview.selected_user_id.clone(),
            user_label: None,
            source_exported_at: preview.export_timestamp,
            items,
        },
    )
    .unwrap();

    let all_acts = core.list_all_game_activities().unwrap();
    let sw_witch_id = all_acts
        .iter()
        .find(|a| a.external_id == "01006c5027060000")
        .unwrap()
        .work_id
        .clone();
    let sw_refrain_us_id = all_acts
        .iter()
        .find(|a| a.external_id == "010058500b3e0000")
        .unwrap()
        .work_id
        .clone();
    let sw_refrain_tc_id = all_acts
        .iter()
        .find(|a| a.external_id == "010055f00b5f6000")
        .unwrap()
        .work_id
        .clone();

    // 2. Cross-platform merge (PC vs Switch) MUST be refused
    let cross_res = core.merge_same_platform_works("test-actor", &pc_work.id, &sw_witch_id);
    assert!(
        matches!(cross_res, Err(looma_core::LoomaError::Validation(_))),
        "Expected Validation error on cross-platform merge, got: {:?}",
        cross_res
    );
    assert!(core.get_entity(&pc_work.id).unwrap().is_some());
    assert!(core.get_entity(&sw_witch_id).unwrap().is_some());

    // 3. Same-platform merge (Switch + Switch) succeeds and migrates activities
    let merged = core
        .merge_same_platform_works("test-actor", &sw_refrain_tc_id, &sw_refrain_us_id)
        .unwrap();
    assert_eq!(merged.id, sw_refrain_tc_id);
    assert!(core.get_entity(&sw_refrain_us_id).unwrap().is_none());

    let tc_acts = core.list_game_activities_for_work(&sw_refrain_tc_id).unwrap();
    assert_eq!(tc_acts.len(), 2);
    let total_secs: u64 = tc_acts.iter().map(|a| a.playtime_seconds).sum();
    assert_eq!(total_secs, 2754);
}
