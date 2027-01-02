use ai1c_rdp::{Cable, Frames, listen};
use serde_json::json;
use std::time::{Duration, Instant};

fn name(tag: &str) -> String {
    format!(r"\\.\pipe\ai1c-test-{tag}-{}", std::process::id())
}
fn connect(n: &str) -> Cable {
    let t = Instant::now();
    loop {
        match Cable::connect(n) {
            Ok(c) => return c,
            Err(e) => assert!(t.elapsed() < Duration::from_secs(5), "{e}"),
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Большой модуль проходит целиком в обе стороны, и чтение не мешает записи.
#[test]
fn carries_big_text() {
    let n = name("big");
    let m = n.clone();
    std::thread::spawn(move || listen(&m, |c| {
        let mut f = Frames::default();
        while let Ok(v) = f.next(&c) {
            c.say(&v).unwrap();
        }
    }));
    let c = connect(&n);
    let text = "Процедура А() // «ёжик»\r\n".repeat(200_000);
    c.say(&json!({"n": 1, "text": text})).unwrap();
    c.say(&json!({"n": 2})).unwrap();
    let mut f = Frames::default();
    assert_eq!(f.next(&c).unwrap()["text"], json!(text));
    assert_eq!(f.next(&c).unwrap()["n"], 2);
}

/// Закрытие прекращает ожидание, второй хозяин имени не появится.
#[test]
fn closes_and_keeps_name() {
    let n = name("close");
    let m = n.clone();
    std::thread::spawn(move || listen(&m, |c| std::mem::forget(c)));
    let c = std::sync::Arc::new(connect(&n));
    assert!(listen(&n, |_| ()).is_err());
    let d = c.clone();
    let t = std::thread::spawn(move || d.read().is_err());
    std::thread::sleep(Duration::from_millis(100));
    c.close();
    assert!(t.join().unwrap());
}

#[test]
fn splits_stream() {
    let mut f = Frames::default();
    let mut b = vec![];
    for t in ["{\"a\":1}", "[2]"] {
        b.extend((t.len() as u32).to_le_bytes());
        b.extend(t.bytes());
    }
    let mut got = vec![];
    for x in b {
        f.push(&[x]);
        got.extend(f.take().unwrap());
    }
    assert_eq!(got, [json!({"a": 1}), json!([2])]);
    f.push(b"GET / HTTP");
    assert!(f.take().is_err());
}
