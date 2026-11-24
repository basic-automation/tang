//! Live check against real feeds (not run in CI): `cargo run -p tang-feed --example smoke -- [opml-url]`.
//! Subscribes, refreshes twice (the second should be mostly 304s), runs discovery on a site URL.
use tang_feed::{discover, engine::Engine, fetch::*, opml, Subscription};

fn now() -> i64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64 }

struct Counting(HttpTransport, std::cell::Cell<(u32, u32)>);
impl Transport for Counting {
    fn get(&self, r: &Request) -> Outcome {
        let o = self.0.get(r);
        let (a, b) = self.1.get();
        self.1.set(match o { Outcome::NotModified => (a + 1, b), Outcome::Fresh { .. } => (a, b + 1), _ => (a, b) });
        o
    }
}

fn main() {
    let dir = tempfile::tempdir().unwrap();
    let mut e = Engine::open(dir.path()).unwrap();
    let t = Counting(HttpTransport::default(), Default::default());
    let subs: Vec<Subscription> = match std::env::args().nth(1) {
        Some(u) => {
            let r = t.0.get(&Request::plain(u, tang_feed::flog::Kind::List));
            let Outcome::Fresh { body, .. } = r else { panic!("opml fetch: {r:?}") };
            opml::import(&String::from_utf8_lossy(&body)).unwrap()
        }
        None => ["https://blog.rust-lang.org/feed.xml", "https://lwn.net/headlines/rss", "https://xkcd.com/atom.xml", "https://www.jsonfeed.org/feed.json", "http://plain.example/feed"]
            .iter().map(|u| Subscription::new(*u, "")).collect(),
    };
    let (added, http) = e.subscribe_all(subs).unwrap();
    println!("subscribed {added}, refused {http} HTTP-only");
    let t0 = std::time::Instant::now();
    let due = e.due(now(), true).unwrap();
    let fetched = tang_feed::engine::fetch_parallel(&t.0, e.requests(&due), tang_feed::engine::FETCH_WORKERS);
    let r = e.refresh(&tang_feed::engine::Replay::new(fetched), &due, now()).unwrap();
    println!("pass 1 (parallel ×{}):", tang_feed::engine::FETCH_WORKERS); print!("       ");
    println!("pass 1: {} fetched, {} new items, {} errors, offline={} in {:?}", r.fetched, r.new_items, r.errors.len(), r.offline, t0.elapsed());
    for (u, err) in r.errors.iter().take(10) { println!("  err {u}: {err}") }
    // Force everything due again to exercise conditional GET.
    for f in e.subs.feeds.clone() { let mut s = e.store.fetch_state(&f.url).unwrap(); s.not_before = 0; s.last_attempt = None; e.store.put_fetch_state(&f.url, &s).unwrap(); }
    t.1.set((0, 0));
    let due = e.due(now(), true).unwrap();
    let r2 = e.refresh(&t, &due, now()).unwrap();
    let (nm, fresh) = t.1.get();
    println!("pass 2: {} fetched, {nm} not-modified, {fresh} full bodies, {} new", r2.fetched, r2.new_items);
    let html = match t.0.get(&Request::plain("https://simonwillison.net/", tang_feed::flog::Kind::Discover)) { Outcome::Fresh { body, .. } => String::from_utf8_lossy(&body).into_owned(), o => panic!("{o:?}") };
    println!("discovery simonwillison.net: {:?}", discover::links_in_html("https://simonwillison.net/", &html));
}
