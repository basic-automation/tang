use tang_feed::fetch::*;

#[test]
fn refuses_http() {
    assert_eq!(check_url("http://x.com/f"), Err(Refused::NotHttps));
    assert!(check_url("HTTPS://x.com/f").is_ok());
    assert!(FetchState::default().request("http://x.com").is_err());
}

#[test]
fn conditional_get_and_backoff() {
    let mut s = FetchState::default();
    assert!(s.due(0, OPEN_REFRESH_AGE_SECS));
    let body = s.apply(100, Outcome::Fresh { body: b"x".to_vec(), etag: Some("\"e\"".into()), last_modified: Some("Mon".into()), retry_after: None }, None);
    assert_eq!(body.as_deref(), Some(&b"x"[..]));
    let r = s.request("https://x.com/f").unwrap();
    assert_eq!(r.if_none_match.as_deref(), Some("\"e\""));
    assert_eq!(r.if_modified_since.as_deref(), Some("Mon"));
    assert!(!s.due(100 + 60, OPEN_REFRESH_AGE_SECS), "fresh within 15 min");
    assert!(s.due(100 + 901, OPEN_REFRESH_AGE_SECS));
    // failures back off exponentially, capped at 24 h
    let mut waits = vec![];
    for i in 0..12 { let t = 10_000 * (i + 1); s.apply(t, Outcome::Failed("x".into()), None); waits.push(s.not_before - t); }
    assert_eq!(waits[0], 900); assert_eq!(waits[1], 1800); assert_eq!(*waits.last().unwrap(), MAX_BACKOFF_SECS);
    assert_eq!(s.last_success, Some(100), "last success kept for the error card");
    // Retry-After respected when longer
    let mut s = FetchState::default();
    s.apply(0, Outcome::Status { code: 429, retry_after: Some(7200) }, None);
    assert_eq!(s.not_before, 7200);
    // 304 resets failures, ttl honoured
    s.apply(8000, Outcome::NotModified, Some(3600));
    assert_eq!((s.failures, s.not_before), (0, 11600));
}

#[test]
fn flog_writes_csv_lines() {
    use tang_feed::flog;
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("feed-log.csv");
    flog::init(p.clone(), "ui");
    flog::event(&["net", &flog::host("https://User@Example.com:443/a?b"), flog::Kind::Thumb.as_str(), "200"]);
    flog::event(&["read", "a,b.com", "12"]);
    let s = std::fs::read_to_string(&p).unwrap();
    let l: Vec<&str> = s.lines().collect();
    assert!(l[0].ends_with(",ui,net,example.com:443,thumb,200"), "{}", l[0]);
    assert!(l[1].ends_with(",ui,read,a;b.com,12"), "commas escaped: {}", l[1]);
    flog_src_is_per_thread(); // same global log: run in sequence, not as a parallel test
}

fn flog_src_is_per_thread() {
    use tang_feed::flog;
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("l.csv");
    flog::init(p.clone(), "ui");
    let p2 = p.clone();
    std::thread::spawn(move || { flog::init(p2, "job"); flog::event(&["job", "start"]); }).join().unwrap();
    flog::event(&["open"]);
    // Workers of a job thread keep the job label.
    let p3 = p.clone();
    std::thread::spawn(move || {
        flog::init(p3, "job");
        let src = flog::src();
        std::thread::scope(|s| { s.spawn(|| { flog::set_src(src); flog::event(&["net", "w.com", "feed", "200"]); }); });
    }).join().unwrap();
    let s = std::fs::read_to_string(&p).unwrap();
    assert!(s.contains(",job,net,w.com"), "{s}");
    assert!(s.contains(",job,job,start") && s.contains(",ui,open"), "{s}");
}

#[test]
fn bot_challenge_says_why_and_backs_off_max() {
    use tang_feed::fetch::{is_challenge, BLOCKED_MSG, MAX_BACKOFF_SECS};
    assert!(is_challenge(Some("challenge")) && is_challenge(Some(" Challenge ")));
    assert!(!is_challenge(None) && !is_challenge(Some("managed")));
    let mut s = FetchState::default();
    assert!(s.apply(100, Outcome::Blocked, None).is_none());
    assert_eq!(s.last_error.as_deref(), Some(BLOCKED_MSG));
    assert_eq!(s.not_before, 100 + MAX_BACKOFF_SECS);
}
