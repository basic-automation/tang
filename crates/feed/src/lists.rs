//! Curated and Git-hosted OPML lists. Network happens only while the Browse lists sheet is open;
//! this module just builds URLs and parses listings.
use crate::model::{ListSource, Subscription};
use serde::Deserialize;

const AWESOME_BASE: &str = "https://raw.githubusercontent.com/plenaryapp/awesome-rss-feeds/master/recommended/with_category/";
/// Files under recommended/with_category, verified against the repo tree on 2026-11-24.
pub const AWESOME_CATEGORIES: &[&str] = &[
            "Android Development",
            "Android",
            "Animal & Wildlife",
            "Apple",
            "Architecture",
            "Beauty",
            "Books",
            "Business & Economy",
            "Cars",
            "Chess",
            "Cricket",
            "Cryptocurrency",
            "Cyber security",
            "DIY",
            "Environment",
            "Fashion",
            "Food",
            "Football",
            "Funny",
            "Gaming",
            "History",
            "Interior design",
            "Memes",
            "Movies",
            "Music",
            "Nature",
            "News",
            "Personal finance",
            "Photography",
            "Programming",
            "Science",
            "Space",
            "Sports",
            "Startups",
            "Tech",
            "Television",
            "Tennis",
            "Travel",
            "UI - UX",
            "Web Development",
            "iOS Development",
];

/// Built-in curated sources, fetched only from raw.githubusercontent.com (no API calls).
/// Paths verified against the repos on 2026-11-24.
pub fn builtins() -> Vec<ListSource> {
    vec![
        ListSource { id: "awesome-rss-feeds".into(), name: "Awesome RSS feeds".into(),
            opml_urls: AWESOME_CATEGORIES.iter().map(|c| format!("{AWESOME_BASE}{}.opml", c.replace(' ', "%20").replace('&', "%26"))).collect(),
            keep_in_sync: false, seen: vec![] },
        ListSource { id: "engineering-blogs".into(), name: "Engineering blogs".into(),
            opml_urls: vec!["https://raw.githubusercontent.com/kilimchoi/engineering-blogs/master/engineering_blogs.opml".into()], keep_in_sync: false, seen: vec![] },
    ]
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Host { GitHub { owner: String, repo: String }, GitLab { host: String, path: String }, Gitea { host: String, owner: String, repo: String }, DirectOpml(String) }

/// Classify what the user pasted into "Add a list from Git".
pub fn classify(url: &str) -> Option<Host> {
    let u = url.trim().trim_end_matches('/').trim_end_matches(".git");
    if !u.starts_with("https://") { return None }
    if u.to_ascii_lowercase().ends_with(".opml") || u.to_ascii_lowercase().ends_with(".xml") { return Some(Host::DirectOpml(u.into())) }
    let rest = &u[8..];
    let (host, path) = rest.split_once('/')?;
    let parts: Vec<&str> = path.split('/').collect();
    match host {
        "github.com" if parts.len() >= 2 => Some(Host::GitHub { owner: parts[0].into(), repo: parts[1].into() }),
        "gitlab.com" if parts.len() >= 2 => Some(Host::GitLab { host: host.into(), path: parts.join("/") }),
        _ if parts.len() >= 2 => Some(Host::Gitea { host: host.into(), owner: parts[0].into(), repo: parts[1].into() }),
        _ => None,
    }
}

/// URL that lists the repository's files (recursive).
pub fn tree_url(h: &Host) -> Option<String> {
    Some(match h {
        Host::GitHub { owner, repo } => format!("https://api.github.com/repos/{owner}/{repo}/git/trees/HEAD?recursive=1"),
        Host::GitLab { host, path } => format!("https://{host}/api/v4/projects/{}/repository/tree?recursive=true&per_page=100", path.replace('/', "%2F")),
        Host::Gitea { host, owner, repo } => format!("https://{host}/api/v1/repos/{owner}/{repo}/git/trees/HEAD?recursive=true"),
        Host::DirectOpml(_) => return None,
    })
}

/// Raw file URL for a path in the repo.
pub fn raw_url(h: &Host, path: &str) -> String {
    match h {
        Host::GitHub { owner, repo } => format!("https://raw.githubusercontent.com/{owner}/{repo}/HEAD/{path}"),
        Host::GitLab { host, path: p } => format!("https://{host}/{p}/-/raw/HEAD/{path}"),
        Host::Gitea { host, owner, repo } => format!("https://{host}/{owner}/{repo}/raw/branch/HEAD/{path}"),
        Host::DirectOpml(u) => u.clone(),
    }
}

#[derive(Deserialize)] struct GhTree { tree: Vec<GhEntry> }
#[derive(Deserialize)] struct GhEntry { path: String, #[serde(rename = "type")] kind: String }

/// `.opml` paths in a tree listing (GitHub/Gitea `{tree:[...]}` or GitLab `[...]`).
pub fn opml_paths(json: &str) -> Vec<String> {
    let entries: Vec<GhEntry> = serde_json::from_str::<GhTree>(json).map(|t| t.tree)
        .or_else(|_| serde_json::from_str::<Vec<GhEntry>>(json)).unwrap_or_default();
    let mut v: Vec<String> = entries.into_iter().filter(|e| e.kind == "blob" && e.path.to_ascii_lowercase().ends_with(".opml")).map(|e| e.path).collect();
    v.sort();
    v
}

/// Summary for an OPML file in the picker: "2 groups · 15 feeds".
pub fn summarize(subs: &[Subscription]) -> String {
    let mut groups: Vec<&String> = vec![];
    for s in subs { for t in &s.tags { if !groups.contains(&t) { groups.push(t) } } }
    format!("{} groups · {} feeds", groups.len(), subs.len())
}

/// "Keep in sync": feeds in the list not yet seen or subscribed — offered, never auto-added.
pub fn new_in_list<'a>(list: &ListSource, current: &'a [Subscription], subscribed: &[Subscription]) -> Vec<&'a Subscription> {
    current.iter().filter(|s| !list.seen.contains(&s.url) && !subscribed.iter().any(|x| x.url == s.url)).collect()
}

/// Category chips for a list card: tag · count, largest first.
pub fn categories(subs: &[Subscription]) -> Vec<(String, usize)> {
    let mut m: Vec<(String, usize)> = vec![];
    for s in subs { for t in &s.tags { match m.iter_mut().find(|x| &x.0 == t) { Some(x) => x.1 += 1, None => m.push((t.clone(), 1)) } } }
    m.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    m
}
