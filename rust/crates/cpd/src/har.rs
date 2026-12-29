// har.rs — scan the responses of a recorded page load (issue #1280).
//
// `--har <file>` reads a HAR file, as DevTools exports it or Playwright's
// `recordHar` writes it, and scans the text responses in it. Each one is
// written to a private temporary folder under a name made from its URL, and
// the run goes on over that folder as it does over any other, so formats,
// filters, reporters and `--baseline` need to know nothing of
// recordings. The folder is removed when the run ends.
//
// A recording also says how often a body came and what that cost, which the
// files alone cannot: bodies received more than once are reported apart from
// the clones.

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use cpd_core::repeats::RepeatedResponse;
use cpd_finder::walker::{Rules, WalkConfig, is_vcs_dir};
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use url::Url;

#[derive(Deserialize)]
struct Har {
    log: Log,
}

#[derive(Deserialize)]
struct Log {
    entries: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    request: Request,
    response: Response,
}

#[derive(Deserialize)]
struct Request {
    url: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Response {
    content: Option<Content>,
    body_size: Option<f64>,
    headers_size: Option<f64>,
    /// Chrome's and Playwright's own field: what came over the network,
    /// headers included, and 0 for a response from the cache.
    #[serde(rename = "_transferSize")]
    transfer_size: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Content {
    mime_type: Option<String>,
    text: Option<String>,
    encoding: Option<String>,
}

impl Response {
    /// Bytes this response took over the network. The format writes -1 for
    /// a size that is not known.
    fn transferred(&self) -> Option<u64> {
        let known = |size: Option<f64>| size.filter(|s| *s >= 0.0).map(|s| s as u64);
        known(self.transfer_size)
            .or_else(|| Some(known(self.body_size)? + known(self.headers_size)?))
    }
}

/// What a recording holds, ready to be written to a folder.
#[derive(Default)]
struct Responses {
    /// Name and text of every file to scan, without those the filters leave
    /// out.
    files: Vec<(String, String)>,
    /// Bodies received more than once, the most repeated bytes first.
    repeats: Vec<RepeatedResponse>,
    /// Text responses of a type no format is known for, by type.
    unknown: BTreeMap<String, usize>,
    /// Responses that came with a body, of any type.
    bodies: usize,
}

/// The responses of a recording in a temporary folder.
pub struct Recording {
    dir: TempDir,
    pub repeats: Vec<RepeatedResponse>,
}

impl Recording {
    /// Read `har` and write out the text responses that a scan with `config`
    /// takes. A recording without one response body is an error: a gate in
    /// CI would otherwise pass on an export that left the contents out.
    pub fn open(har: &Path, config: &WalkConfig) -> Result<Self, String> {
        let name = har.display();
        let bytes = std::fs::read(har).map_err(|e| format!("cannot read {name}: {e}"))?;
        let responses =
            read(&bytes, har, config).map_err(|e| format!("{name} is not a HAR file: {e}"))?;
        if responses.bodies == 0 {
            return Err(format!(
                "{name} holds no response bodies. In DevTools use \"Export HAR (with content)\"; \
                 in Playwright record with `content: 'embed'`"
            ));
        }
        if !responses.unknown.is_empty() {
            eprintln!("{}", unknown_warning(&responses.unknown));
        }
        let dir = TempDir::new()?;
        for (name, text) in &responses.files {
            let path = dir.0.join(name);
            path.parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(&path, text))
                .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        }
        Ok(Self {
            dir,
            repeats: responses.repeats,
        })
    }

    /// The folder to scan.
    pub fn path(&self) -> &Path {
        &self.dir.0
    }
}

fn unknown_warning(unknown: &BTreeMap<String, usize>) -> String {
    let total: usize = unknown.values().sum();
    let types: Vec<String> = unknown
        .iter()
        .map(|(mime, count)| format!("{mime} ({count})"))
        .collect();
    let responses = if total == 1 { "response" } else { "responses" };
    format!(
        "Warning: --har: skipped {total} text {responses} of a type jscpd has no format for: {}",
        types.join(", ")
    )
}

fn read(bytes: &[u8], file: &Path, config: &WalkConfig) -> Result<Responses, String> {
    // Some tools start the file with a byte order mark.
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let har: Har = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;

    let rules = Rules::new(config);
    let format = |name: &str, text: &str| rules.format_of_text(Path::new(name), text);
    // The patterns see a response under the HAR file, as the walk does.
    let root = std::fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());

    let mut found = Responses::default();
    let mut names = Names::default();
    // Whether the filters take each body under each path, and each body's
    // entry in `seen`, in the order of the recording.
    let mut taken: HashMap<(String, usize), bool> = HashMap::new();
    let mut bodies: HashMap<String, usize> = HashMap::new();
    let mut seen: Vec<RepeatedResponse> = Vec::new();

    for entry in har.log.entries {
        let transferred = entry.response.transferred();
        let Some(content) = entry.response.content else {
            continue;
        };
        let Some(raw) = content.text.filter(|text| !text.is_empty()) else {
            continue;
        };
        found.bodies += 1;
        let mime = essence(content.mime_type.as_deref().unwrap_or_default());
        let kind = Kind::of(&mime);
        if kind == Kind::Binary {
            continue;
        }
        let Some(url) = Url::parse(&entry.request.url)
            .ok()
            .filter(|url| matches!(url.scheme(), "http" | "https"))
        else {
            continue;
        };
        let Some(text) = decode(raw, content.encoding.as_deref()) else {
            continue;
        };

        let mut name = file_name(&url);
        if let Kind::Text(extension) = kind {
            name = with_extension(name, extension, |name| format(name, &text));
        }
        let known = format(&name, &text);

        let size = text.len() as u64;
        let body = *bodies.entry(text.clone()).or_insert_with(|| {
            seen.push(RepeatedResponse {
                count: 0,
                files: Vec::new(),
                size,
                transferred: Some(0),
            });
            seen.len() - 1
        });
        let response = &mut seen[body];
        // The same body under the same path is one file, however often it
        // came; another path makes another file, and a clone.
        let taken = *taken.entry((name, body)).or_insert_with_key(|(name, _)| {
            let unique = names.take(name, |other| format(other, &text) == known);
            let taken = rules.selects_text(Path::new(&unique), file, &root, &text);
            if taken {
                response.files.push(unique.clone());
                if known.is_some() {
                    found.files.push((unique, text));
                }
            }
            taken
        });
        if !taken {
            continue;
        }
        response.count += 1;
        response.transferred = response.transferred.zip(transferred).map(|(a, b)| a + b);
        if known.is_none() && mime.starts_with("text/") {
            *found.unknown.entry(mime).or_default() += 1;
        }
    }

    seen.retain(|response| response.count > 1);
    seen.sort_by_key(|response| std::cmp::Reverse(response.extra()));
    found.repeats = seen;
    Ok(found)
}

/// The body as text; None for bytes that are not UTF-8.
fn decode(raw: String, encoding: Option<&str>) -> Option<String> {
    if encoding != Some("base64") {
        return Some(raw);
    }
    String::from_utf8(BASE64.decode(raw.trim()).ok()?).ok()
}

/// A MIME type without its parameters, in lower case.
fn essence(mime: &str) -> String {
    let essence = mime.split(';').next().unwrap_or_default();
    essence.trim().to_ascii_lowercase()
}

/// What a MIME type says about a response.
#[derive(Debug, PartialEq)]
enum Kind {
    /// Text of the format this file extension stands for.
    Text(&'static str),
    /// Images, fonts, sound and video: nothing to compare.
    Binary,
    /// The URL has to say it.
    Unknown,
}

impl Kind {
    fn of(mime: &str) -> Self {
        let (family, subtype) = mime.split_once('/').unwrap_or((mime, ""));
        match (family, subtype) {
            ("image" | "font" | "audio" | "video", _) => Self::Binary,
            (_, s) if s.starts_with("font") || s.starts_with("x-font") => Self::Binary,
            (_, "javascript" | "x-javascript" | "ecmascript" | "x-ecmascript") => Self::Text("js"),
            (_, "typescript" | "x-typescript") => Self::Text("ts"),
            (_, "jsx") => Self::Text("jsx"),
            (_, "css") => Self::Text("css"),
            (_, "html" | "xhtml+xml") => Self::Text("html"),
            (_, "json") => Self::Text("json"),
            (_, "xml") => Self::Text("xml"),
            (_, "markdown") => Self::Text("md"),
            (_, s) if s.ends_with("+json") => Self::Text("json"),
            (_, s) if s.ends_with("+xml") => Self::Text("xml"),
            _ => Self::Unknown,
        }
    }
}

/// `name`, with `extension` added when a walk would give it another format
/// or none without it: a dev server sends `App.tsx` compiled to JavaScript,
/// `/users` may be JSON, and the walk does not know `APP.JS`. A mapping of
/// the extension (`--formats-exts typescript:js`) holds here as on files.
fn with_extension(
    name: String,
    extension: &str,
    format: impl Fn(&str) -> Option<String>,
) -> String {
    // No response is named `?.js`, so no mapping of a name gets in the way.
    match format(&name) == format(&format!("?.{extension}")) {
        true => name,
        false => format!("{name}.{extension}"),
    }
}

/// The longest name of a folder or file, and of the whole path. Every
/// platform takes these below a temporary folder.
const LONGEST_PART: usize = 120;
const LONGEST_NAME: usize = 600;

/// Host and path of `url` as a relative path with forward slashes. The query
/// stays out: it often carries tokens, and reports are shared.
fn file_name(url: &Url) -> String {
    let mut host = url.host_str().unwrap_or("unknown").to_string();
    if let Some(port) = url.port() {
        host.push_str(&format!("_{port}"));
    }
    let mut parts = vec![file_part(&host)];
    parts.extend(
        url.path()
            .split('/')
            .filter(|part| !part.is_empty())
            .map(file_part),
    );
    if url.path().ends_with('/') {
        parts.push("index.html".to_string());
    }
    let name = parts.join("/");
    if name.len() <= LONGEST_NAME {
        return name;
    }
    let last = parts.last().cloned().unwrap_or_default();
    format!("{}/{}/{last}", parts[0], digest(&name))
}

/// One part of a URL as a file name every platform takes.
fn file_part(part: &str) -> String {
    let mut name: String = part
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    // Windows drops a dot at the end of a name, and `..` would leave the
    // folder.
    if name.ends_with('.') {
        name.pop();
        name.push('_');
    }
    if is_device(&name) {
        name.insert(0, '_');
    }
    if steers_walk(&name) {
        name.replace_range(..1, "_");
    }
    if name.len() <= LONGEST_PART {
        return name;
    }
    // Keep the start, to read it, and the extension.
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if extension.len() <= 10 => (stem, format!(".{extension}")),
        _ => (name.as_str(), String::new()),
    };
    let start: String = stem.chars().take(20).collect();
    format!("{start}-{}{extension}", digest(&name))
}

/// Names that would keep other responses out of the walk: the ignore files
/// it reads and the folders of a version control system it leaves out.
fn steers_walk(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name == ".ignore" || name == ".gitignore" || is_vcs_dir(name.as_ref())
}

/// Names Windows keeps for devices, with any extension.
fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).to_ascii_lowercase();
    match stem.as_str() {
        "con" | "prn" | "aux" | "nul" => true,
        _ => stem
            .strip_prefix("com")
            .or_else(|| stem.strip_prefix("lpt"))
            .is_some_and(|n| matches!(n.as_bytes(), [b'1'..=b'9'])),
    }
}

/// FNV-1a, so that a name is the same in every run and on every platform.
fn digest(text: &str) -> String {
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
    });
    format!("{hash:016x}")
}

/// The names given so far, in lower case: some file systems do not tell
/// `App.js` from `app.js`.
#[derive(Default)]
struct Names {
    files: HashSet<String>,
    folders: HashSet<String>,
    /// The number to try next for a name that is taken, so that a page that
    /// polls one URL all day does not count from 2 for every response. A
    /// name once taken stays taken, so no lower number is ever free.
    next: HashMap<String, usize>,
}

impl Names {
    /// `wanted`, or the first of `app-2.js`, `app-3.js` ... that is free. A
    /// name has to be `alike`, that is keep the format of `wanted`:
    /// `Makefile-2` is no makefile, so the second one is `2/Makefile`.
    fn take(&mut self, wanted: &str, alike: impl Fn(&str) -> bool) -> String {
        let (host, path) = wanted.split_once('/').unwrap_or(("unknown", wanted));
        // `/app.js` and `/app.js/chunk` cannot be a file and a folder of the
        // same name: the later one gives way.
        let flat = match self.below_a_file(wanted) {
            true => format!("{host}/{}", file_part(path)),
            false => wanted.to_string(),
        };
        let file = path.rsplit('/').next().unwrap_or(path);
        // The dot of the file's name, not of a folder's.
        let start = flat.rfind('/').map_or(0, |slash| slash + 1);
        let end = flat.rfind('.').filter(|dot| *dot > start);
        let (stem, extension) = flat.split_at(end.unwrap_or(flat.len()));

        let name = if alike(&flat) && self.free(&flat) {
            flat.clone()
        } else {
            let key = flat.to_lowercase();
            let mut n = self.next.get(&key).copied().unwrap_or(2);
            let name = loop {
                let numbered = format!("{stem}-{n}{extension}");
                if self.free(&numbered) {
                    if alike(&numbered) {
                        break numbered;
                    }
                    let elsewhere = format!("{host}/{n}/{file}");
                    if self.free(&elsewhere) {
                        break elsewhere;
                    }
                }
                n += 1;
            };
            self.next.insert(key, n + 1);
            name
        };
        self.files.insert(name.to_lowercase());
        self.folders
            .extend(folders(&name).map(|folder| folder.to_lowercase()));
        name
    }

    fn free(&self, name: &str) -> bool {
        let lower = name.to_lowercase();
        !self.files.contains(&lower) && !self.folders.contains(&lower) && !self.below_a_file(name)
    }

    fn below_a_file(&self, name: &str) -> bool {
        folders(name).any(|folder| self.files.contains(&folder.to_lowercase()))
    }
}

/// Every folder on the way to `name`.
fn folders(name: &str) -> impl Iterator<Item = &str> {
    name.match_indices('/').map(|(slash, _)| &name[..slash])
}

/// A folder of this run alone, removed when it is dropped. Responses can
/// hold private data, so other users of the machine cannot open it.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Result<Self, String> {
        static NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        #[cfg_attr(not(unix), expect(unused_mut))]
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        let started = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos());
        let path = std::env::temp_dir().join(format!(
            "cpd-har-{}-{started}-{}",
            std::process::id(),
            NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        // Fails when the folder exists: it would be someone else's.
        builder
            .create(&path)
            .map_err(|e| format!("cannot create {}: {e}", path.display()))?;
        Ok(Self(path))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn entry(url: &str, mime: &str, text: &str) -> Value {
        json!({
            "request": {"url": url},
            "response": {"content": {"mimeType": mime, "text": text}, "bodySize": -1},
        })
    }

    fn parse(bytes: &[u8]) -> Result<Responses, String> {
        read(bytes, Path::new("page.har"), &WalkConfig::default())
    }

    fn open(har: &Path) -> Result<Recording, String> {
        Recording::open(har, &WalkConfig::default())
    }

    fn responses(entries: &[Value]) -> Responses {
        let har = json!({"log": {"version": "1.2", "entries": entries}});
        parse(har.to_string().as_bytes()).unwrap()
    }

    fn names(entries: &[Value]) -> Vec<String> {
        let files = responses(entries).files;
        files.into_iter().map(|(name, _)| name).collect()
    }

    fn name_of(url: &str, mime: &str) -> String {
        names(&[entry(url, mime, "x")]).remove(0)
    }

    #[test]
    fn a_file_is_named_by_host_and_path() {
        let js = "text/javascript; charset=utf-8";
        for (url, name) in [
            ("https://a.com/js/app.js", "a.com/js/app.js"),
            ("https://a.com/js/app.js?token=secret#x", "a.com/js/app.js"),
            ("http://localhost:8080/app.js", "localhost_8080/app.js"),
            ("https://a.com//x/../app.mjs", "a.com/app.mjs"),
            ("https://a.com/a:b|c.js", "a.com/a_b_c.js"),
            ("https://a.com/aux.js", "a.com/_aux.js"),
            ("https://a.com/%2e%2e/%2e%2e/app.js", "a.com/app.js"),
        ] {
            assert_eq!(name_of(url, js), name, "{url}");
        }
        assert_eq!(name_of("https://a.com", "text/html"), "a.com/index.html");
        assert_eq!(
            name_of("https://a.com/docs/", "text/html"),
            "a.com/docs/index.html"
        );
    }

    #[test]
    fn the_mime_type_wins_over_the_extension() {
        for (url, mime, name) in [
            (
                "https://a.com/App.tsx",
                "text/javascript",
                "a.com/App.tsx.js",
            ),
            (
                "https://a.com/gtag/js",
                "application/javascript",
                "a.com/gtag/js.js",
            ),
            ("https://a.com/page.php", "text/html", "a.com/page.php.html"),
            (
                "https://a.com/users",
                "application/hal+json",
                "a.com/users.json",
            ),
            (
                "https://a.com/app.js.map",
                "application/json",
                "a.com/app.js.map",
            ),
            ("https://a.com/APP.JS", "text/javascript", "a.com/APP.JS.js"),
            (
                "https://a.com/feed",
                "application/rss+xml",
                "a.com/feed.xml",
            ),
        ] {
            assert_eq!(name_of(url, mime), name, "{url} as {mime}");
        }
    }

    #[test]
    fn the_extension_decides_when_the_mime_type_does_not() {
        for mime in ["", "text/plain", "application/octet-stream", "x-unknown"] {
            assert_eq!(name_of("https://a.com/x.ts", mime), "a.com/x.ts", "{mime}");
        }
        let found = responses(&[
            entry("https://a.com/about", "text/x-component", "1:\"a\""),
            entry("https://a.com/blob", "application/octet-stream", "x"),
        ]);
        assert!(found.files.is_empty());
        assert_eq!(found.bodies, 2);
        assert_eq!(
            unknown_warning(&found.unknown),
            "Warning: --har: skipped 1 text response of a type jscpd has no format for: text/x-component (1)"
        );
    }

    #[test]
    fn images_fonts_media_and_other_schemes_are_left_out() {
        let entries = [
            entry("https://a.com/a.svg", "image/svg+xml", "<svg/>"),
            entry("https://a.com/a.woff2", "font/woff2", "x"),
            entry("https://a.com/b.js", "application/font-woff", "x"),
            entry("https://a.com/a.mp4", "video/mp4", "x"),
            entry("data:text/css,a{}", "text/css", "a{}"),
            entry("https://a.com/empty.js", "text/javascript", ""),
        ];
        assert!(names(&entries).is_empty());
    }

    #[test]
    fn base64_bodies_are_decoded() {
        let mut encoded = entry("https://a.com/a.js", "text/javascript", "bGV0IGEgPSAxOw==");
        encoded["response"]["content"]["encoding"] = json!("base64");
        let mut binary = entry("https://a.com/b.js", "text/javascript", "//79");
        binary["response"]["content"]["encoding"] = json!("base64");
        assert_eq!(
            responses(&[encoded, binary]).files,
            [("a.com/a.js".to_string(), "let a = 1;".to_string())]
        );
    }

    #[test]
    fn two_bodies_never_share_a_name() {
        let js = "text/javascript";
        let entries = [
            entry("https://a.com/load.js?m=1", js, "one"),
            entry("https://a.com/load.js?m=2", js, "two"),
            entry("https://a.com/LOAD.js", js, "three"),
            entry("https://a.com/load.js/chunk.js", js, "four"),
            entry("https://a.com/load.js?m=3", js, "one"),
            entry("https://a.com/Makefile?m=1", "text/plain", "five"),
            entry("https://a.com/Makefile?m=2", "text/plain", "six"),
            entry("https://a.com/load.js/Makefile", "text/plain", "seven"),
        ];
        assert_eq!(
            names(&entries),
            [
                "a.com/load.js",
                "a.com/load-2.js",
                "a.com/LOAD-3.js",
                "a.com/load.js_chunk.js",
                "a.com/Makefile",
                "a.com/2/Makefile",
                "a.com/3/Makefile",
            ]
        );
    }

    #[test]
    fn a_url_polled_all_day_keeps_its_names_in_order() {
        let mut names = Names::default();
        let taken: Vec<String> = (0..50_000)
            .map(|_| names.take("a.com/poll.json", |_| true))
            .collect();
        assert_eq!(taken[0], "a.com/poll.json");
        assert_eq!(taken[1], "a.com/poll-2.json");
        // Counting from 2 for every name would take minutes to get here.
        assert_eq!(taken[49_999], "a.com/poll-50000.json");
    }

    #[test]
    fn long_names_are_cut_and_stay_apart() {
        let long = |end: &str| format!("https://a.com/{}{end}.js", "x".repeat(300));
        let deep = format!("https://a.com/{}app.js", "folder/".repeat(200));
        let (a, b) = (
            name_of(&long("a"), "text/javascript"),
            name_of(&long("b"), "text/javascript"),
        );
        assert_ne!(a, b);
        assert!(a.len() < 130 && a.ends_with(".js"), "{a}");
        let deep = name_of(&deep, "text/javascript");
        assert!(deep.len() < 130 && deep.ends_with("/app.js"), "{deep}");
    }

    #[test]
    fn repeated_bodies_are_counted_with_their_bytes() {
        let sized = |url: &str, text: &str, bytes: i64| {
            let mut e = entry(url, "text/javascript", text);
            e["response"]["_transferSize"] = json!(bytes);
            e
        };
        let found = responses(&[
            sized("https://a.com/small.js", "ab", 10),
            sized("https://a.com/lib.js?v=1", "library", 100),
            sized("https://a.com/lib.js?v=2", "library", 0),
            sized("https://b.com/lib.js", "library", 90),
            sized("https://a.com/small.js", "ab", -1),
            sized("https://a.com/once.js", "once", 5),
        ]);
        assert_eq!(
            found.repeats,
            [
                RepeatedResponse {
                    count: 3,
                    files: vec!["a.com/lib.js".into(), "b.com/lib.js".into()],
                    size: 7,
                    transferred: Some(190),
                },
                RepeatedResponse {
                    count: 2,
                    files: vec!["a.com/small.js".into()],
                    size: 2,
                    // One of the two does not say.
                    transferred: None,
                },
            ]
        );
        // Both places the library came from are files, so it is a clone too.
        assert_eq!(found.files.len(), 4);
    }

    #[test]
    fn without_a_transfer_size_body_and_headers_count() {
        let sized = |body: i64, headers: i64| {
            let mut e = entry("https://a.com/a.js", "text/javascript", "x");
            e["response"]["bodySize"] = json!(body);
            e["response"]["headersSize"] = json!(headers);
            e
        };
        let transferred =
            |first: Value, second: Value| responses(&[first, second]).repeats[0].transferred;
        assert_eq!(transferred(sized(40, 2), sized(30, 1)), Some(73));
        // A total without the headers of one of them would be too low.
        assert_eq!(transferred(sized(40, 2), sized(40, -1)), None);
        assert_eq!(transferred(sized(40, 2), sized(-1, 2)), None);
    }

    #[test]
    fn a_byte_order_mark_is_skipped_and_other_json_is_an_error() {
        assert!(parse(b"\xEF\xBB\xBF{\"log\":{\"entries\":[]}}").is_ok());
        assert!(parse(b"{\"entries\":[]}").is_err());
        assert!(parse(b"PK\x03\x04").is_err());
    }

    #[test]
    fn the_folder_goes_with_the_recording() {
        let har = json!({"log": {"entries": [
            entry("https://a.com/js/a.js", "text/javascript", "let a;"),
        ]}});
        let project = crate::testing::project(&[("page.har", &har.to_string())]);
        let recording = open(&project.join("page.har")).ok().unwrap();
        let dir = recording.path().to_path_buf();
        assert_eq!(
            std::fs::read_to_string(dir.join("a.com/js/a.js")).unwrap(),
            "let a;"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&dir).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700);
        }
        drop(recording);
        assert!(!dir.exists());
    }

    #[test]
    fn a_recording_without_bodies_says_how_to_make_one_with_them() {
        let har = json!({"log": {"entries": [{
            "request": {"url": "https://a.com/a.js"},
            "response": {"content": {"mimeType": "text/javascript", "size": 10}},
        }]}});
        let project = crate::testing::project(&[("page.har", &har.to_string())]);
        let error = open(&project.join("page.har")).err().unwrap();
        assert!(error.contains("no response bodies"), "{error}");
        assert!(error.contains("with content"), "{error}");
    }
}
