//! Tests against a real gambar server. They are ignored by default; run them with
//! `POTRET_TEST_SERVER=http://127.0.0.1:8081 POTRET_TEST_TOKEN=... cargo test -- --include-ignored`
//! (see `scripts/test-gambar`). Every upload is temporary and deleted afterwards.

use potret_core::{Client, Error};
use serde_json::{json, Value};

fn env() -> (String, String) {
    let server = std::env::var("POTRET_TEST_SERVER").expect("POTRET_TEST_SERVER not set");
    let token = std::env::var("POTRET_TEST_TOKEN").expect("POTRET_TEST_TOKEN not set");
    (server, token)
}

fn client() -> Client {
    let (server, token) = env();
    Client::new(&server, &token).temporary(true)
}

/// Permanently delete test uploads (allowed for this token's own temporary session uploads).
fn delete(code: &str) {
    let (server, token) = env();
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "delete_image", "arguments": {"codes": [code]}}});
    let mut r = ureq::post(format!("{server}/mcp"))
        .header("Authorization", format!("Bearer {token}"))
        .header("Accept", "application/json, text/event-stream")
        .send_json(&body)
        .expect("delete request");
    let v: Value = r.body_mut().read_json().expect("delete reply");
    assert_ne!(
        v.pointer("/result/isError").and_then(Value::as_bool),
        Some(true),
        "delete failed: {v}"
    );
    assert!(v.get("error").is_none(), "delete failed: {v}");
}

/// A small valid PNG: `w`×`h` RGB with a gradient, IHDR/IDAT/IEND only (no metadata blocks).
fn png(w: u32, h: u32) -> Vec<u8> {
    fn crc(data: &[u8]) -> u32 {
        let mut c = 0xffff_ffffu32;
        for &b in data {
            c ^= b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 {
                    0xedb8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
        }
        !c
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut c = kind.to_vec();
        c.extend_from_slice(data);
        out.extend_from_slice(&c);
        out.extend_from_slice(&crc(&c).to_be_bytes());
    }
    let mut raw = Vec::new();
    for y in 0..h {
        raw.push(0); // filter: none
        for x in 0..w {
            raw.extend_from_slice(&[(x * 255 / w) as u8, (y * 255 / h) as u8, 0x80]);
        }
    }
    // zlib with stored (uncompressed) blocks
    let mut z = vec![0x78, 0x01];
    for (i, block) in raw.chunks(65535).enumerate() {
        let last = (i + 1) * 65535 >= raw.len();
        z.push(last as u8);
        z.extend_from_slice(&(block.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(block.len() as u16)).to_le_bytes());
        z.extend_from_slice(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in &raw {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());

    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

// LAB-96-P1: an uploaded PNG gets a link whose public URL serves the same image.
#[test]
#[ignore = "needs a gambar server"]
fn upload_returns_working_link() {
    let (server, _) = env();
    let dir = std::env::temp_dir().join(format!("potret-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("shot.png");
    let data = png(64, 48);
    std::fs::write(&path, &data).unwrap();

    let link = client().upload(&path, "potret test").expect("upload");
    assert!(
        link.url.starts_with(&server),
        "link {} not on {server}",
        link.url
    );
    assert!(link.url.ends_with(&format!("{}.png", link.code)));

    let mut r = ureq::get(&link.url).call().expect("fetch link");
    assert_eq!(r.status().as_u16(), 200);
    let served = r.body_mut().read_to_vec().unwrap();
    assert_eq!(served, data, "served bytes differ from the uploaded PNG");

    delete(&link.code);
    std::fs::remove_dir_all(&dir).ok();
}

// LAB-96-P2: a wrong token is reported as a bad token.
#[test]
#[ignore = "needs a gambar server"]
fn wrong_token_is_bad_token() {
    let (server, _) = env();
    let c = Client::new(&server, "this-is-not-a-real-token-0123456789abcdef");
    assert_eq!(c.check(), Err(Error::BadToken));
    assert_eq!(
        c.upload_bytes("a.png", &png(2, 2), "t"),
        Err(Error::BadToken)
    );
}

// LAB-96-P3: gambar's per-file refusal reaches the caller as that reason.
#[test]
#[ignore = "needs a gambar server"]
fn refused_file_reports_gambar_reason() {
    let err = client()
        .upload_bytes("notes.png", b"this is not an image", "t")
        .expect_err("a text file must be refused");
    match err {
        Error::Gambar(why) => assert!(why.contains("unsupported"), "reason was {why:?}"),
        other => panic!("expected a gambar refusal, got {other:?}"),
    }
}

// LAB-96-P4: no error text or Debug output contains the token.
#[test]
#[ignore = "needs a gambar server"]
fn token_never_in_errors() {
    let (server, token) = env();
    let wrong = "zz-leak-check-token-zz-0123456789abcdef";
    let errs = vec![
        Client::new(&server, wrong).check().unwrap_err(),
        Client::new("http://127.0.0.1:1", wrong)
            .check()
            .unwrap_err(),
        client().upload_bytes("x.png", b"nope", "t").unwrap_err(),
        client()
            .upload(std::path::Path::new("/nonexistent/shot.png"), "t")
            .unwrap_err(),
    ];
    for e in errs {
        for s in [e.to_string(), format!("{e:?}")] {
            assert!(
                !s.contains(wrong) && !s.contains(&token),
                "token leaked in {s:?}"
            );
            assert!(!s.contains("/u/"), "session URL leaked in {s:?}");
        }
    }
    assert!(!format!("{:?}", client()).contains(&token));
}
