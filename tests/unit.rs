use std::io::Write;

use eikabill_server::auth::{hash_password, verify_password};
use eikabill_server::db::open_db;
use eikabill_server::ebill::parse_ebill_archive;
use eikabill_server::snowflake::SnowflakeGen;
use eikabill_server::util::{allocate_cents, sha256_hex, to_cents};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

// 由 Node 版 crypto.scrypt 生成的兼容性夹具（密码 parity-pass-123）
const NODE_HASH_FIXTURE: &str = "scrypt$8jOTL805AU6Jn3nc_Yfl-Q$CNlXMvZeroH8fttk3KOT51LtIXV65fJYYuo030L4T8ocs9kzCf32jFAYN5b5yrgJeUGKc10OKlbbfQKVj1bb1A";

#[test]
fn scrypt_verifies_node_hash_fixture() {
    assert!(verify_password("parity-pass-123", NODE_HASH_FIXTURE));
    assert!(!verify_password("wrong-pass", NODE_HASH_FIXTURE));
    assert!(!verify_password("parity-pass-123", "not-a-hash"));
}

#[test]
fn scrypt_roundtrip() {
    let hash = hash_password("secret-123").expect("hash");
    assert!(hash.starts_with("scrypt$"));
    assert!(verify_password("secret-123", &hash));
    assert!(!verify_password("secret-124", &hash));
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
fn db_initializes_v9_schema() {
    let dir = tempfile::tempdir().unwrap();
    let conn = open_db(dir.path()).expect("open fresh db");
    let version: i64 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(version, 9);
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(count >= 10);
    drop(conn);
    // 再次打开已有 v9 库应正常
    let conn2 = open_db(dir.path()).expect("reopen v9 db");
    assert!(conn2.prepare("SELECT id FROM bills LIMIT 1").is_ok());
}
