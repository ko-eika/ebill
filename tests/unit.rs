use std::io::Write;

use eikabill_server::auth::{hash_password, needs_rehash, verify_password};
use eikabill_server::db::{latest_schema_version, migrate, open_db, Migration};
use eikabill_server::ebill::parse_ebill_archive;
use eikabill_server::snowflake::SnowflakeGen;
use eikabill_server::util::{allocate_cents, sha256_hex, to_cents};
use rusqlite::Connection;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

// 由 Node 版 crypto.scrypt 生成的兼容性夹具（密码 parity-pass-123）
const NODE_HASH_FIXTURE: &str = "scrypt$8jOTL805AU6Jn3nc_Yfl-Q$CNlXMvZeroH8fttk3KOT51LtIXV65fJYYuo030L4T8ocs9kzCf32jFAYN5b5yrgJeUGKc10OKlbbfQKVj1bb1A";

#[test]
fn legacy_scrypt_fixture_still_verifies() {
    assert!(verify_password("parity-pass-123", NODE_HASH_FIXTURE));
    assert!(!verify_password("wrong-pass", NODE_HASH_FIXTURE));
    assert!(needs_rehash(NODE_HASH_FIXTURE), "旧 scrypt 哈希应待升级");
}

#[test]
fn new_hashes_are_argon2id() {
    let hash = hash_password("secret-123").expect("hash");
    assert!(hash.starts_with("$argon2id$"), "{hash}");
    assert!(!needs_rehash(&hash));
    assert!(verify_password("secret-123", &hash));
    assert!(!verify_password("secret-124", &hash));
    // 每次盐不同，同一密码的哈希不应相同
    let again = hash_password("secret-123").expect("hash");
    assert_ne!(hash, again);
    assert!(verify_password("secret-123", &again));
}

#[test]
fn argon2_accepts_spring_style_prefix() {
    let hash = hash_password("secret-123").expect("hash");
    let prefixed = format!("{{argon2}}{hash}");
    assert!(verify_password("secret-123", &prefixed));
    assert!(!verify_password("secret-124", &prefixed));
    assert!(!needs_rehash(&prefixed));
}

#[test]
fn malformed_hashes_are_rejected() {
    assert!(!verify_password("x", "not-a-hash"));
    assert!(!verify_password("x", "scrypt$onlysalt"));
    assert!(!verify_password("x", "$argon2id$broken"));
    assert!(!verify_password("x", "{argon2}$argon2id$broken"));
    assert!(needs_rehash("not-a-hash"));
}

#[test]
fn allocate_cents_keeps_total() {
    let shares = allocate_cents(100, &[1.0, 1.0, 1.0]);
    assert_eq!(shares, vec![34, 33, 33]);
    assert_eq!(shares.iter().sum::<i64>(), 100);
    let shares = allocate_cents(101, &[0.0, 0.0]);
    assert_eq!(shares, vec![51, 50]);
    let shares = allocate_cents(999, &[1.5, 2.5, 6.0]);
    assert_eq!(shares.iter().sum::<i64>(), 999);
    assert!(allocate_cents(50, &[]).is_empty());
}

#[test]
fn snowflake_monotonic_and_bits() {
    let mut gen = SnowflakeGen::new(5).expect("gen");
    let mut prev: u64 = 0;
    let mut ids = Vec::new();
    for _ in 0..200 {
        let id: u64 = gen.next_id().expect("id").parse().unwrap();
        assert!(id > prev);
        assert_eq!((id >> 12) & 1023, 5);
        prev = id;
        ids.push(id);
    }
    // 序列号在 0..=4095 内递增或随毫秒重置
    let seq0 = ids[0] & 4095;
    let seq1 = ids[1] & 4095;
    assert!(seq1 == seq0 + 1 || seq1 == 0);
    assert!(SnowflakeGen::new(1024).is_err());
}

fn build_minimal_ebill() -> Vec<u8> {
    let file_bytes = b"hello ebill";
    let sha = sha256_hex(file_bytes);
    let now = 1_767_225_600_000i64;
    let ledger = serde_json::json!({
        "ledger": { "name": "测试账本", "description": "", "color": "#2563eb", "createdAt": now, "updatedAt": now },
        "members": [{ "id": "1001", "name": "甲", "role": "owner", "permission": "admin", "joinedAt": now }],
        "categories": [{ "id": "2001", "name": "分类", "color": "#f97316", "icon": "food", "parentId": null }],
        "bills": [{
            "id": "4001", "title": "账目", "amount": 12.34, "date": "2026-12-28",
            "paymentDetails": [{ "id": "5001", "categoryId": "2001", "memberId": "1001", "amount": 12.34, "paidAt": "2026-12-28 10:00" }],
            "bearerDetails": [{ "memberId": "1001", "amount": 12.34 }],
            "note": "", "attachments": ["3001"], "createdBy": "1001", "createdAt": now, "updatedAt": now
        }],
        "settlements": [],
        "attachmentFolders": [],
        "attachments": [{ "id": "3001", "name": "a.txt", "type": "text/plain", "size": file_bytes.len(), "sha256": sha, "folderId": null, "file": format!("files/{sha}"), "createdAt": now, "updatedAt": now }]
    });
    let ledger_bytes = serde_json::to_vec_pretty(&ledger).unwrap();
    let manifest = serde_json::json!({
        "format": "eikabill-ledger", "formatVersion": 1, "appVersion": "0.1.0",
        "exportedAt": "2026-12-28T00:00:00.000Z", "idAlgorithm": "snowflake-2020",
        "ledgerId": "999", "ledgerName": "测试账本",
        "ledgerSha256": sha256_hex(&ledger_bytes),
        "files": [{ "path": format!("files/{sha}"), "sha256": sha, "size": file_bytes.len() }]
    });
    let manifest_bytes = serde_json::to_vec_pretty(&manifest).unwrap();
    let mut cursor = std::io::Cursor::new(Vec::new());
    {
        let mut w = ZipWriter::new(&mut cursor);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        w.start_file("ledger.json", opts).unwrap();
        w.write_all(&ledger_bytes).unwrap();
        w.start_file("manifest.json", opts).unwrap();
        w.write_all(&manifest_bytes).unwrap();
        w.start_file(format!("files/{sha}"), opts).unwrap();
        w.write_all(file_bytes).unwrap();
        w.finish().unwrap();
    }
    cursor.into_inner()
}

#[test]
fn ebill_parse_valid_and_corrupt() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("valid.ebill");
    let bytes = build_minimal_ebill();
    std::fs::write(&path, &bytes).unwrap();
    let parsed = parse_ebill_archive(&path).expect("parse valid");
    assert_eq!(parsed.manifest.ledger_name, "测试账本");
    assert_eq!(parsed.data.bills.len(), 1);
    assert_eq!(to_cents(parsed.data.bills[0].amount), 1234);

    // 破坏 ledger.json 但保留原 manifest -> 校验和不匹配
    let tampered = bytes.clone();
    let pos = tampered
        .windows(10)
        .position(|w| w == b"{ \"ledger\"")
        .unwrap_or(0);
    let _ = pos;
    let mut bad_zip_cursor = std::io::Cursor::new(Vec::new());
    {
        let mut w = ZipWriter::new(&mut bad_zip_cursor);
        let opts = SimpleFileOptions::default();
        w.start_file("ledger.json", opts).unwrap();
        w.write_all(b"{\"bad\":true}").unwrap();
        w.start_file("manifest.json", opts).unwrap();
        w.write_all(b"{\"format\":\"eikabill-ledger\",\"formatVersion\":1,\"files\":[],\"ledgerSha256\":\"deadbeef\"}").unwrap();
        w.finish().unwrap();
    }
    let bad_path = dir.path().join("bad.ebill");
    std::fs::write(&bad_path, bad_zip_cursor.into_inner()).unwrap();
    let err = parse_ebill_archive(&bad_path).unwrap_err();
    assert_eq!(err.status, 400);
    assert_eq!(err.code, "EBILL_CHECKSUM_MISMATCH");

    // 非 zip
    let not_zip = dir.path().join("notzip.ebill");
    std::fs::write(&not_zip, b"plain text").unwrap();
    let err = parse_ebill_archive(&not_zip).unwrap_err();
    assert_eq!(err.code, "INVALID_EBILL");
}

#[test]
fn db_initializes_latest_schema() {
    let dir = tempfile::tempdir().unwrap();
    let conn = open_db(dir.path()).expect("open fresh db");
    let version: i64 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(version, latest_schema_version());
    assert_eq!(version, 11);
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(count >= 15);
    for table in [
        "ai_providers",
        "ai_provider_shares",
        "ai_models",
        "ai_user_prefs",
    ] {
        assert_eq!(
            count_of(
                &conn,
                &format!(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='{table}'"
                )
            ),
            1,
            "应创建 {table}"
        );
    }
    drop(conn);
    // 再次打开已是最新版本的库应正常
    let conn2 = open_db(dir.path()).expect("reopen latest db");
    assert!(conn2.prepare("SELECT id FROM bills LIMIT 1").is_ok());
}

fn user_version_of(conn: &Connection) -> i64 {
    conn.pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap()
}

fn count_of(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |r| r.get(0)).unwrap()
}

#[test]
fn db_records_baseline_migration() {
    assert_eq!(latest_schema_version(), 11);
    let dir = tempfile::tempdir().unwrap();
    let conn = open_db(dir.path()).expect("open fresh db");
    assert_eq!(user_version_of(&conn), 11);
    let (name, checksum): (String, String) = conn
        .query_row(
            "SELECT name, checksum FROM schema_migrations WHERE version = 9",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(name, "0001_baseline_v9");
    assert_eq!(checksum.len(), 64, "校验和应为 sha256 hex");
    let (name10, checksum10): (String, String) = conn
        .query_row(
            "SELECT name, checksum FROM schema_migrations WHERE version = 10",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(name10, "0002_ai");
    assert_eq!(checksum10.len(), 64);
    let (name11, checksum11): (String, String) = conn
        .query_row(
            "SELECT name, checksum FROM schema_migrations WHERE version = 11",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(name11, "0003_ai_providers");
    assert_eq!(checksum11.len(), 64);
    assert_eq!(count_of(&conn, "SELECT COUNT(*) FROM schema_migrations"), 3);
}

#[test]
fn db_reopen_is_idempotent_and_keeps_data() {
    let dir = tempfile::tempdir().unwrap();
    let applied_at = {
        let conn = open_db(dir.path()).unwrap();
        conn.execute(
            "INSERT INTO users (id, username, display_name, password_hash, created_at)
             VALUES ('u1', 'tester', 'Tester', 'x', 1)",
            [],
        )
        .unwrap();
        conn.query_row(
            "SELECT applied_at FROM schema_migrations WHERE version = 9",
            [],
            |r| r.get::<_, i64>(0),
        )
        .unwrap()
    };
    let conn = open_db(dir.path()).unwrap();
    assert_eq!(user_version_of(&conn), 11);
    assert_eq!(count_of(&conn, "SELECT COUNT(*) FROM users"), 1);
    assert_eq!(count_of(&conn, "SELECT COUNT(*) FROM schema_migrations"), 3);
    let applied_at2: i64 = conn
        .query_row(
            "SELECT applied_at FROM schema_migrations WHERE version = 9",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(applied_at, applied_at2, "重开不应重写迁移记录");
}

#[test]
fn db_backfills_legacy_v9_without_migration_table() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("eika-bill.db");
    let tables_before = {
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(include_str!("../migrations/0001_baseline_v9.sql"))
            .unwrap();
        conn.pragma_update(None, "user_version", 9).unwrap();
        conn.execute(
            "INSERT INTO users (id, username, display_name, password_hash, created_at)
             VALUES ('legacy', 'legacy-user', 'Legacy', 'x', 1)",
            [],
        )
        .unwrap();
        count_of(
            &conn,
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table'",
        )
    };
    let conn = open_db(dir.path()).expect("open legacy v9 db");
    assert_eq!(user_version_of(&conn), 11, "旧 v9 库应升级到最新版本");
    let tables_after = count_of(
        &conn,
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table'",
    );
    assert_eq!(
        tables_after,
        tables_before + 5,
        "应新增 schema_migrations、AI 偏好表与供应商 / 共享 / 模型三张表"
    );
    assert_eq!(count_of(&conn, "SELECT COUNT(*) FROM schema_migrations"), 3);
    assert_eq!(
        count_of(
            &conn,
            "SELECT COUNT(*) FROM schema_migrations WHERE version = 9 AND name = '0001_baseline_v9'"
        ),
        1,
        "基线迁移应被补记"
    );
    assert_eq!(count_of(&conn, "SELECT COUNT(*) FROM users"), 1);
}

#[test]
fn db_rejects_older_and_newer_schema_versions() {
    // 低于基线：拒绝启动且不写入任何内容
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("eika-bill.db");
    {
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch("CREATE TABLE legacy (id TEXT);")
            .unwrap();
        conn.pragma_update(None, "user_version", 5).unwrap();
    }
    let err = open_db(dir.path()).unwrap_err();
    assert!(err.contains('5') && err.contains("v9"), "{err}");
    {
        let conn = Connection::open(&db_path).unwrap();
        assert_eq!(
            count_of(
                &conn,
                "SELECT COUNT(*) FROM sqlite_master WHERE name='schema_migrations'"
            ),
            0,
            "被拒绝的库不应被写入"
        );
    }

    // 高于当前程序支持：拒绝启动
    let dir2 = tempfile::tempdir().unwrap();
    {
        let conn = Connection::open(dir2.path().join("eika-bill.db")).unwrap();
        conn.pragma_update(None, "user_version", 99).unwrap();
    }
    let err = open_db(dir2.path()).unwrap_err();
    assert!(err.contains("99") && err.contains("高于"), "{err}");
}

#[test]
fn migrate_applies_pending_migrations_in_order() {
    let mut conn = Connection::open_in_memory().unwrap();
    let migrations = [
        Migration {
            version: 9,
            name: "0001_base",
            sql: "CREATE TABLE t1 (id TEXT PRIMARY KEY);",
        },
        Migration {
            version: 10,
            name: "0002_add_t2",
            sql: "CREATE TABLE t2 (id TEXT PRIMARY KEY);",
        },
        Migration {
            version: 11,
            name: "0003_add_col",
            sql: "ALTER TABLE t1 ADD COLUMN note TEXT NOT NULL DEFAULT '';",
        },
    ];
    migrate(&mut conn, &migrations).unwrap();
    assert_eq!(user_version_of(&conn), 11);
    assert_eq!(count_of(&conn, "SELECT COUNT(*) FROM schema_migrations"), 3);
    assert_eq!(
        count_of(&conn, "SELECT COUNT(*) FROM sqlite_master WHERE name='t2'"),
        1
    );
    conn.prepare("SELECT note FROM t1").unwrap();
    let names: Vec<String> = conn
        .prepare("SELECT name FROM schema_migrations ORDER BY version")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    assert_eq!(names, vec!["0001_base", "0002_add_t2", "0003_add_col"]);

    // 幂等：再次执行不改动版本与记录
    let before: Vec<i64> = conn
        .prepare("SELECT applied_at FROM schema_migrations ORDER BY version")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    migrate(&mut conn, &migrations).unwrap();
    assert_eq!(user_version_of(&conn), 11);
    let after: Vec<i64> = conn
        .prepare("SELECT applied_at FROM schema_migrations ORDER BY version")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    assert_eq!(before, after);
}

#[test]
fn migrate_rolls_back_failed_migration() {
    let mut conn = Connection::open_in_memory().unwrap();
    let migrations = [
        Migration {
            version: 9,
            name: "0001_base",
            sql: "CREATE TABLE t1 (id TEXT PRIMARY KEY);",
        },
        Migration {
            version: 10,
            name: "0002_bad",
            sql: "CREATE TABLE t2 (id TEXT PRIMARY KEY); THIS IS NOT SQL;",
        },
    ];
    let err = migrate(&mut conn, &migrations).unwrap_err();
    assert!(err.contains("0002_bad"), "{err}");
    assert_eq!(user_version_of(&conn), 9, "失败迁移不应推进 user_version");
    assert_eq!(
        count_of(&conn, "SELECT COUNT(*) FROM sqlite_master WHERE name='t2'"),
        0,
        "失败迁移的建表应被回滚"
    );
    assert_eq!(count_of(&conn, "SELECT COUNT(*) FROM schema_migrations"), 1);
}

#[test]
fn migrate_rejects_non_ascending_versions() {
    let mut conn = Connection::open_in_memory().unwrap();
    let migrations = [
        Migration {
            version: 9,
            name: "0001_a",
            sql: "SELECT 1;",
        },
        Migration {
            version: 9,
            name: "0002_b",
            sql: "SELECT 1;",
        },
    ];
    let err = migrate(&mut conn, &migrations).unwrap_err();
    assert!(err.contains("严格递增"), "{err}");
    assert_eq!(user_version_of(&conn), 0, "校验失败不应写入任何内容");
}

#[test]
fn db_migrates_v10_ai_models_to_provider_and_models() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("eika-bill.db");
    {
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(include_str!("../migrations/0001_baseline_v9.sql"))
            .unwrap();
        conn.execute_batch(include_str!("../migrations/0002_ai.sql"))
            .unwrap();
        conn.pragma_update(None, "user_version", 10).unwrap();
        conn.execute_batch(
            "INSERT INTO users (id, username, display_name, password_hash, created_at) VALUES
               ('u1', 'alice', 'Alice', 'x', 1),
               ('u2', 'bob', 'Bob', 'x', 1);
             INSERT INTO ai_models (id, owner_id, name, base_url, api_key, model, temperature,
                max_tokens, reasoning, supports_tools, supports_vision, extra_body, enabled,
                visibility, created_at, updated_at) VALUES
               ('101', 'u1', 'Qwen A', 'http://127.0.0.1:1234/v1', 'k1', 'qwen/qwen3.5-9b', 0.2,
                1024, 0, 1, 1, '{\"top_p\":0.9}', 1, 'shared', 1000, 2000),
               ('102', 'u1', 'Qwen B', 'http://127.0.0.1:1234/v1', 'k1', 'qwen/qwen3.5-4b', 0.3,
                2048, 0, 1, 0, '', 1, 'shared', 1100, 2100),
               ('103', 'u1', 'Reasoner', 'https://api.example.com/v1', 'k2', 'r1', 0.1,
                4096, 1, 0, 0, '', 1, 'private', 1200, 2200);
             INSERT INTO ai_model_shares (model_id, user_id, created_at) VALUES
               ('101', 'u2', 1300),
               ('102', 'u2', 1310);
             INSERT INTO ai_user_prefs (user_id, default_model_id, updated_at) VALUES
               ('u2', '101', 1400);",
        )
        .unwrap();
    }
    let conn = open_db(dir.path()).expect("migrate v10 -> v11");
    assert_eq!(user_version_of(&conn), 11);

    // 同供应商同密钥同可见性同授权名单的两个旧模型合并到一个供应商；不同地址的模型单独成供应商
    assert_eq!(count_of(&conn, "SELECT COUNT(*) FROM ai_providers"), 2);
    assert_eq!(count_of(&conn, "SELECT COUNT(*) FROM ai_models"), 3);
    let p_a: String = conn
        .query_row(
            "SELECT provider_id FROM ai_models WHERE id = '101'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let p_b: String = conn
        .query_row(
            "SELECT provider_id FROM ai_models WHERE id = '102'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let p_c: String = conn
        .query_row(
            "SELECT provider_id FROM ai_models WHERE id = '103'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(p_a, p_b, "同配置旧模型应并入同一供应商");
    assert_ne!(p_a, p_c, "不同接口地址的模型应分属不同供应商");
    assert_eq!(
        count_of(&conn, "SELECT COUNT(*) FROM ai_providers WHERE id = 'p101'"),
        1
    );
    assert_eq!(
        count_of(
            &conn,
            "SELECT COUNT(*) FROM ai_provider_shares WHERE provider_id = 'p101' AND user_id = 'u2'"
        ),
        1
    );
    let (name, protocol, base_url, api_key, visibility): (String, String, String, String, String) =
        conn.query_row(
            "SELECT name, protocol, base_url, api_key, visibility FROM ai_providers WHERE id = 'p101'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .unwrap();
    assert_eq!(name, "Qwen A");
    assert_eq!(protocol, "openai");
    assert_eq!(base_url, "http://127.0.0.1:1234/v1");
    assert_eq!(api_key, "k1");
    assert_eq!(visibility, "shared");

    // 旧能力映射：vision / reasoning / max_tokens / extra_body / 测试记录字段保留
    let (ctx, max_out, inputs, levels, mapping, default_level, extra, tools): (
        i64,
        i64,
        String,
        String,
        String,
        String,
        String,
        i64,
    ) = conn
        .query_row(
            "SELECT context_window, max_output_tokens, input_types, reasoning_levels,
                    reasoning_mapping, default_reasoning_level, extra_body, supports_tools
             FROM ai_models WHERE id = '101'",
            [],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                ))
            },
        )
        .unwrap();
    assert_eq!(ctx, 32768);
    assert_eq!(max_out, 1024);
    assert_eq!(inputs, "[\"text\",\"image\"]");
    assert_eq!(levels, "[\"off\"]");
    assert_eq!(default_level, "off");
    assert!(mapping.contains("reasoning_effort"));
    assert_eq!(extra, "{\"top_p\":0.9}");
    assert_eq!(tools, 1);

    let (inputs_c, levels_c, mapping_c, default_c): (String, String, String, String) = conn
        .query_row(
            "SELECT input_types, reasoning_levels, reasoning_mapping, default_reasoning_level
             FROM ai_models WHERE id = '103'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap();
    assert_eq!(inputs_c, "[\"text\"]");
    assert_eq!(levels_c, "[\"off\",\"low\",\"medium\",\"high\"]");
    assert_eq!(default_c, "medium");
    assert!(mapping_c.contains("\"medium\":{\"reasoning_effort\":\"medium\"}"));

    // 模型 id 不变，默认模型偏好保持有效；旧表已移除
    let pref: String = conn
        .query_row(
            "SELECT default_model_id FROM ai_user_prefs WHERE user_id = 'u2'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(pref, "101");
    for gone in ["ai_model_shares", "ai_models_v11"] {
        assert_eq!(
            count_of(
                &conn,
                &format!("SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='{gone}'")
            ),
            0
        );
    }
    // 外键级联：删除供应商会级联删模型并清空默认模型偏好
    conn.execute("DELETE FROM ai_providers WHERE id = 'p101'", [])
        .unwrap();
    assert_eq!(
        count_of(
            &conn,
            "SELECT COUNT(*) FROM ai_models WHERE id IN ('101','102')"
        ),
        0
    );
    assert_eq!(
        count_of(
            &conn,
            "SELECT COUNT(*) FROM ai_user_prefs WHERE user_id = 'u2' AND default_model_id IS NULL"
        ),
        1
    );
    assert_eq!(
        count_of(&conn, "SELECT COUNT(*) FROM ai_models WHERE id = '103'"),
        1
    );
}
