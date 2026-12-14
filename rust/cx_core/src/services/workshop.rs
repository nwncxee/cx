//! Pure `no_std` + `alloc` Steam Workshop core: VDF/ACF parsers, cross-platform
//! Steam library discovery, virtual case-folded file indexing, load-order planning,
//! conflict detection, and `cx-workshop.cfg` serialization.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

/// Neverwinter Nights: Enhanced Edition Steam App / Workshop ID.
pub const NWN_APP_ID: &str = "704450";

/// Priority band below local `override/` (`11M` unused in retail; `SOURCEOVERRIDE:` is dev-only).
pub const PRIORITY_BAND_BELOW_OVERRIDE: u32 = 11_000_000;
/// Priority band strictly above local `override/` (`12_000_000`), leaving room for local override below it.
pub const PRIORITY_BAND_ABOVE_OVERRIDE: u32 = 12_000_001;
/// Development priority band strictly below stock `DEVELOPMENT:` (`71,000,000`) and above NWSync/HAKs.
pub const DEV_PRIORITY_BAND_BELOW_ROOT: u32 = 70_000_000;
/// Development priority band strictly above stock `DEVELOPMENT:` (`71,000,000`) and below vaults (`80M+`).
pub const DEV_PRIORITY_BAND_ABOVE_ROOT: u32 = 71_000_001;

/// Maximum nesting depth accepted by the Valve KeyValues/VDF parser.
const MAX_VDF_DEPTH: usize = 32;

/// Parsed node from a Valve KeyValues (`.vdf` / `.acf`) document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VdfNode {
    Text(String),
    Block(Vec<(String, VdfNode)>),
}

impl VdfNode {
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text(s) => Some(s.as_str()),
            Self::Block(_) => None,
        }
    }

    pub fn as_block(&self) -> Option<&[(String, VdfNode)]> {
        match self {
            Self::Block(entries) => Some(entries.as_slice()),
            Self::Text(_) => None,
        }
    }

    pub fn get_ci(&self, key: &str) -> Option<&VdfNode> {
        let entries = self.as_block()?;
        for (k, v) in entries {
            if k.eq_ignore_ascii_case(key) {
                return Some(v);
            }
        }
        None
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum VdfTok {
    Str(String),
    LBrace,
    RBrace,
}

fn tokenize_vdf(mut input: &[u8]) -> Option<Vec<VdfTok>> {
    if input.starts_with(&[0xEF, 0xBB, 0xBF]) {
        input = &input[3..];
    }
    let mut toks = Vec::new();
    let mut i = 0usize;
    let n = input.len();
    while i < n {
        let b = input[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b == b'/' && i + 1 < n && input[i + 1] == b'/' {
            i += 2;
            while i < n && input[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'{' {
            toks.push(VdfTok::LBrace);
            i += 1;
            continue;
        }
        if b == b'}' {
            toks.push(VdfTok::RBrace);
            i += 1;
            continue;
        }
        if b == b'"' {
            i += 1;
            let mut buf = Vec::new();
            let mut closed = false;
            while i < n {
                let c = input[i];
                if c == b'"' {
                    i += 1;
                    closed = true;
                    break;
                }
                if c == b'\\' && i + 1 < n {
                    let next = input[i + 1];
                    match next {
                        b'"' => buf.push(b'"'),
                        b'\\' => buf.push(b'\\'),
                        b'n' => buf.push(b'\n'),
                        b't' => buf.push(b'\t'),
                        other => {
                            buf.push(b'\\');
                            buf.push(other);
                        }
                    }
                    i += 2;
                    continue;
                }
                buf.push(c);
                i += 1;
            }
            if !closed {
                return None;
            }
            toks.push(VdfTok::Str(String::from_utf8_lossy(&buf).into_owned()));
            continue;
        }
        // Conditional tag like [$WIN32] attached after a pair/block: skip to matching ']'.
        if b == b'[' {
            while i < n && input[i] != b']' && input[i] != b'\n' {
                i += 1;
            }
            if i < n && input[i] == b']' {
                i += 1;
            }
            continue;
        }
        let start = i;
        while i < n {
            let c = input[i];
            if c.is_ascii_whitespace() || c == b'{' || c == b'}' || c == b'"' {
                break;
            }
            if c == b'/' && i + 1 < n && input[i + 1] == b'/' {
                break;
            }
            i += 1;
        }
        if i > start {
            toks.push(VdfTok::Str(
                String::from_utf8_lossy(&input[start..i]).into_owned(),
            ));
        }
    }
    Some(toks)
}

/// Parse Valve KeyValues text (`libraryfolders.vdf`, `appworkshop_704450.acf`) into a root block.
pub fn parse_vdf(input: &[u8]) -> Option<VdfNode> {
    let toks = tokenize_vdf(input)?;
    if toks.is_empty() {
        return None;
    }
    let mut stack: Vec<(Option<String>, Vec<(String, VdfNode)>)> = vec![(None, Vec::new())];
    let mut idx = 0usize;
    while idx < toks.len() {
        match &toks[idx] {
            VdfTok::RBrace => {
                if stack.len() <= 1 {
                    return None;
                }
                let (key_opt, entries) = stack.pop()?;
                let key = key_opt?;
                if let Some(parent) = stack.last_mut() {
                    parent.1.push((key, VdfNode::Block(entries)));
                }
                idx += 1;
            }
            VdfTok::LBrace => {
                // Unexpected block without key.
                return None;
            }
            VdfTok::Str(key) => {
                idx += 1;
                if idx >= toks.len() {
                    return None;
                }
                match &toks[idx] {
                    VdfTok::Str(val) => {
                        if let Some(top) = stack.last_mut() {
                            top.1.push((key.clone(), VdfNode::Text(val.clone())));
                        }
                        idx += 1;
                    }
                    VdfTok::LBrace => {
                        if stack.len() >= MAX_VDF_DEPTH {
                            return None;
                        }
                        stack.push((Some(key.clone()), Vec::new()));
                        idx += 1;
                    }
                    VdfTok::RBrace => {
                        return None;
                    }
                }
            }
        }
    }
    // Tolerate a single unclosed brace at EOF? Valve tools write valid braces, so require clean balance
    // only on nested blocks, or collapse cleanly only if stack len == 1.
    if stack.len() != 1 {
        return None;
    }
    let (_, entries) = stack.pop()?;
    if entries.is_empty() {
        None
    } else {
        Some(VdfNode::Block(entries))
    }
}

/// Steam library entry parsed from `libraryfolders.vdf`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SteamLibrary {
    pub path: String,
    pub has_nwn: bool,
}

fn unwrap_root_block<'a>(node: &'a VdfNode, expected: &str) -> Option<&'a [(String, VdfNode)]> {
    if let Some(child) = node.get_ci(expected) {
        return child.as_block();
    }
    node.as_block()
}

/// Parse modern and legacy `libraryfolders.vdf` schemas.
pub fn parse_library_folders(bytes: &[u8]) -> Vec<SteamLibrary> {
    let Some(root) = parse_vdf(bytes) else {
        return Vec::new();
    };
    let Some(entries) = unwrap_root_block(&root, "libraryfolders") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (k, v) in entries {
        match v {
            // Modern schema: "0" { "path" "/path" "apps" { "704450" "..." } }
            VdfNode::Block(_) => {
                if let Some(path) = v.get_ci("path").and_then(|p| p.as_text())
                    && !path.is_empty()
                {
                    let has_nwn = v
                        .get_ci("apps")
                        .and_then(|apps| apps.get_ci(NWN_APP_ID))
                        .is_some();
                    out.push(SteamLibrary {
                        path: path.to_string(),
                        has_nwn,
                    });
                }
            }
            // Legacy schema: "1" "/srv/games/SteamLibrary"
            VdfNode::Text(path) => {
                if !k.is_empty() && k.chars().all(|c| c.is_ascii_digit()) && !path.is_empty() {
                    out.push(SteamLibrary {
                        path: path.clone(),
                        has_nwn: false,
                    });
                }
            }
        }
    }
    out
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InstalledAcfEntry {
    pub size: u64,
    pub time_updated: u64,
    pub manifest: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AcfDetailEntry {
    pub time_updated: u64,
    pub time_touched: u64,
    pub flags: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppWorkshopManifest {
    pub has_installed_section: bool,
    pub installed: BTreeMap<u64, InstalledAcfEntry>,
    pub details: BTreeMap<u64, AcfDetailEntry>,
}

fn parse_u64_ascii(s: &str) -> Option<u64> {
    let t = s.trim();
    if t.is_empty() || !t.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    t.parse::<u64>().ok()
}

/// Parse Steam's `appworkshop_704450.acf`.
pub fn parse_appworkshop_acf(bytes: &[u8]) -> AppWorkshopManifest {
    let mut out = AppWorkshopManifest::default();
    let Some(root) = parse_vdf(bytes) else {
        return out;
    };
    let Some(entries) = unwrap_root_block(&root, "AppWorkshop") else {
        return out;
    };
    for (section_key, section_val) in entries {
        if section_key.eq_ignore_ascii_case("WorkshopItemsInstalled") {
            if let Some(items) = section_val.as_block() {
                out.has_installed_section = true;
                for (id_str, item_node) in items {
                    if let Some(id) = parse_u64_ascii(id_str) {
                        let size = item_node
                            .get_ci("size")
                            .and_then(|n| n.as_text())
                            .and_then(parse_u64_ascii)
                            .unwrap_or(0);
                        let time_updated = item_node
                            .get_ci("timeupdated")
                            .and_then(|n| n.as_text())
                            .and_then(parse_u64_ascii)
                            .unwrap_or(0);
                        let manifest = item_node
                            .get_ci("manifest")
                            .and_then(|n| n.as_text())
                            .unwrap_or("")
                            .to_string();
                        out.installed.insert(
                            id,
                            InstalledAcfEntry {
                                size,
                                time_updated,
                                manifest,
                            },
                        );
                    }
                }
            }
        } else if section_key.eq_ignore_ascii_case("WorkshopItemDetails")
            && let Some(items) = section_val.as_block()
        {
            for (id_str, item_node) in items {
                if let Some(id) = parse_u64_ascii(id_str) {
                    let time_updated = item_node
                        .get_ci("timeupdated")
                        .and_then(|n| n.as_text())
                        .and_then(parse_u64_ascii)
                        .unwrap_or(0);
                    let time_touched = item_node
                        .get_ci("timetouched")
                        .and_then(|n| n.as_text())
                        .and_then(parse_u64_ascii)
                        .unwrap_or(0);
                    let flags = item_node
                        .get_ci("flags")
                        .and_then(|n| n.as_text())
                        .and_then(parse_u64_ascii)
                        .map(|v| u32::try_from(v).unwrap_or(u32::MAX))
                        .unwrap_or(0);
                    out.details.insert(
                        id,
                        AcfDetailEntry {
                            time_updated,
                            time_touched,
                            flags,
                        },
                    );
                }
            }
        }
    }
    out
}

/// Environment snapshot collected from OS APIs for platform-independent path planning.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SteamEnv {
    pub is_windows: bool,
    pub custom_path: String,
    pub exe_dir: String,
    pub home: String,
    pub xdg_data_home: String,
    pub program_files_x86: String,
    pub program_files: String,
    pub registry_steam_paths: Vec<String>,
}

/// A candidate Steam Workshop content root + matching `appworkshop_704450.acf` path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkshopRootCandidate {
    pub content_dir: String,
    pub acf_path: String,
    pub priority: u8,
    pub source_label: &'static str,
}

/// Normalize path separators (`\` on Windows, `/` on POSIX), resolve `.` and `..`,
/// and strip trailing separators except filesystem roots (`/` or `C:\`).
pub fn normalize_path(raw: &str, is_windows: bool) -> String {
    let mut trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let mut unc_buf: String;
    if is_windows {
        if let Some(rest) = trimmed.strip_prefix("\\\\?\\").or_else(|| trimmed.strip_prefix("//?/"))
        {
            if let Some(unc_rest) = rest
                .get(..4)
                .filter(|s| s.eq_ignore_ascii_case("unc\\") || s.eq_ignore_ascii_case("unc/"))
                .map(|_| &rest[4..])
            {
                unc_buf = String::with_capacity(2 + unc_rest.len());
                unc_buf.push_str("\\\\");
                unc_buf.push_str(unc_rest);
                trimmed = &unc_buf;
            } else {
                let rb = rest.as_bytes();
                if rb.len() >= 2 && rb[0].is_ascii_alphabetic() && rb[1] == b':' {
                    trimmed = rest;
                }
            }
        }
    }
    normalize_path_inner(trimmed, is_windows)
}

fn normalize_path_inner(trimmed: &str, is_windows: bool) -> String {
    if trimmed.is_empty() {
        return String::new();
    }
    let sep = if is_windows { '\\' } else { '/' };
    let mut prefix = String::new();
    let mut rest_start = 0usize;
    let mut rooted = false;

    let b = trimmed.as_bytes();
    if is_windows {
        // Drive prefix e.g. C:\ or C:
        if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
            prefix.push((b[0] as char).to_ascii_uppercase());
            prefix.push(':');
            rest_start = 2;
            if b.len() > 2 && (b[2] == b'\\' || b[2] == b'/') {
                prefix.push('\\');
                rooted = true;
                rest_start = 3;
            }
        } else if (b.starts_with(b"\\\\") || b.starts_with(b"//")) && b.len() > 2 {
            // UNC \\server\share (keep authority + share immutable above `..`)
            prefix.push_str("\\\\");
            rooted = true;
            let mut p = 2usize;
            while p < b.len() && (b[p] == b'\\' || b[p] == b'/') {
                p += 1;
            }
            let srv_start = p;
            while p < b.len() && b[p] != b'\\' && b[p] != b'/' {
                p += 1;
            }
            let srv = &trimmed[srv_start..p];
            if !srv.is_empty() {
                prefix.push_str(srv);
                while p < b.len() && (b[p] == b'\\' || b[p] == b'/') {
                    p += 1;
                }
                let shr_start = p;
                while p < b.len() && b[p] != b'\\' && b[p] != b'/' {
                    p += 1;
                }
                let shr = &trimmed[shr_start..p];
                if !shr.is_empty() {
                    prefix.push('\\');
                    prefix.push_str(shr);
                    prefix.push('\\');
                    while p < b.len() && (b[p] == b'\\' || b[p] == b'/') {
                        p += 1;
                    }
                    rest_start = p;
                } else {
                    rest_start = trimmed.len();
                }
            } else {
                rest_start = trimmed.len();
            }
        } else if b[0] == b'\\' || b[0] == b'/' {
            prefix.push('\\');
            rooted = true;
            rest_start = 1;
        }
    } else if b[0] == b'/' {
        prefix.push('/');
        rooted = true;
        rest_start = 1;
    }

    fn push_norm_seg<'a>(stack: &mut Vec<&'a str>, seg: &'a str, rooted: bool) {
        if seg.is_empty() || seg == "." {
            return;
        }
        if seg == ".." {
            if let Some(&last) = stack.last() {
                if last != ".." {
                    stack.pop();
                } else if !rooted {
                    stack.push("..");
                }
            } else if !rooted {
                stack.push("..");
            }
        } else {
            stack.push(seg);
        }
    }

    let mut stack: Vec<&str> = Vec::new();
    if is_windows {
        for seg in trimmed[rest_start..].split(['/', '\\']) {
            push_norm_seg(&mut stack, seg, rooted);
        }
    } else {
        for seg in trimmed[rest_start..].split('/') {
            push_norm_seg(&mut stack, seg, rooted);
        }
    }

    let mut out = prefix;
    for (idx, seg) in stack.iter().enumerate() {
        if idx > 0 {
            out.push(sep);
        }
        out.push_str(seg);
    }
    out
}

/// Join `base` and `rel` cleanly without double separators.
pub fn join_path(base: &str, rel: &str, is_windows: bool) -> String {
    let b_norm = normalize_path(base, is_windows);
    let rel_trim = if is_windows {
        rel.trim_start_matches(['/', '\\'])
    } else {
        rel.trim_start_matches('/')
    };
    if b_norm.is_empty() {
        return normalize_path(rel_trim, is_windows);
    }
    if rel_trim.is_empty() {
        return b_norm;
    }
    let sep = if is_windows { '\\' } else { '/' };
    let mut joined = b_norm;
    if !joined.ends_with('/') && (!is_windows || !joined.ends_with('\\')) {
        joined.push(sep);
    }
    joined.push_str(rel_trim);
    normalize_path(&joined, is_windows)
}

/// Canonical deduplication key (slash-unified, ASCII-lowercased on Windows).
pub fn dedup_key(path: &str, is_windows: bool) -> String {
    let mut s = normalize_path(path, is_windows);
    if is_windows {
        s = s.replace('\\', "/");
        s.make_ascii_lowercase();
    }
    while s.len() > 1
        && s.ends_with('/')
        && !(is_windows && s.len() == 3 && s.as_bytes()[1] == b':')
    {
        s.pop();
    }
    s
}

/// Parent directory of `path`, if any (`None` at filesystem or UNC share roots).
pub fn parent_dir(path: &str, is_windows: bool) -> Option<String> {
    let norm = normalize_path(path, is_windows);
    if norm.is_empty() {
        return None;
    }
    if !is_windows {
        if norm == "/" {
            return None;
        }
        let pos = norm.rfind('/')?;
        return if pos == 0 {
            Some(String::from("/"))
        } else {
            Some(norm[..pos].to_string())
        };
    }
    let b = norm.as_bytes();
    if norm.starts_with("\\\\") {
        let segs = norm[2..].split('\\').filter(|s| !s.is_empty()).count();
        if segs <= 2 {
            return None;
        }
        let pos = norm.rfind('\\')?;
        let parent = &norm[..pos];
        let parent_segs = parent[2..].split('\\').filter(|s| !s.is_empty()).count();
        return if parent_segs == 2 {
            Some(format!("{parent}\\"))
        } else {
            Some(parent.to_string())
        };
    }
    if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        if norm.len() <= 3 {
            return None;
        }
        let pos = norm.rfind('\\')?;
        return if pos == 2 {
            Some(norm[..3].to_string())
        } else {
            Some(norm[..pos].to_string())
        };
    }
    if norm == "\\" {
        return None;
    }
    let pos = norm.rfind('\\')?;
    if pos == 0 {
        Some(String::from("\\"))
    } else {
        Some(norm[..pos].to_string())
    }
}

/// Last path component (file or folder name).
pub fn base_name(path: &str) -> &str {
    let trimmed = path.trim_end_matches(['/', '\\']);
    match trimmed.rfind(['/', '\\']) {
        Some(pos) => &trimmed[pos + 1..],
        None => trimmed,
    }
}

/// Enumerate candidate Steam client installation roots (before checking disk existence).
pub fn candidate_steam_roots(env: &SteamEnv) -> Vec<String> {
    let mut raw = Vec::new();
    if env.is_windows {
        for p in &env.registry_steam_paths {
            if !p.is_empty() {
                raw.push(p.clone());
            }
        }
        if !env.program_files_x86.is_empty() {
            raw.push(join_path(&env.program_files_x86, "Steam", true));
        }
        if !env.program_files.is_empty() {
            raw.push(join_path(&env.program_files, "Steam", true));
        }
        raw.push(String::from("C:\\Steam"));
    } else {
        if !env.xdg_data_home.is_empty() {
            raw.push(join_path(&env.xdg_data_home, "Steam", false));
        }
        if !env.home.is_empty() {
            raw.push(join_path(&env.home, ".local/share/Steam", false));
            raw.push(join_path(&env.home, ".steam/steam", false));
            raw.push(join_path(&env.home, ".steam/root", false));
            raw.push(join_path(&env.home, ".steam/debian-installation", false));
            raw.push(join_path(
                &env.home,
                ".var/app/com.valvesoftware.Steam/.local/share/Steam",
                false,
            ));
            raw.push(join_path(
                &env.home,
                ".var/app/com.valvesoftware.Steam/data/Steam",
                false,
            ));
            raw.push(join_path(
                &env.home,
                "snap/steam/common/.local/share/Steam",
                false,
            ));
            raw.push(join_path(&env.home, "snap/steam/common/.steam/steam", false));
        }
    }

    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for p in raw {
        let norm = normalize_path(&p, env.is_windows);
        if norm.is_empty() {
            continue;
        }
        let key = dedup_key(&norm, env.is_windows);
        if seen.insert(key) {
            out.push(norm);
        }
    }
    out
}

fn push_candidate(
    out: &mut Vec<WorkshopRootCandidate>,
    seen: &mut BTreeSet<String>,
    is_windows: bool,
    content_dir: String,
    acf_path: String,
    priority: u8,
    source_label: &'static str,
) {
    let norm_content = normalize_path(&content_dir, is_windows);
    let norm_acf = normalize_path(&acf_path, is_windows);
    if norm_content.is_empty() {
        return;
    }
    let key = dedup_key(&norm_content, is_windows);
    if seen.insert(key) {
        out.push(WorkshopRootCandidate {
            content_dir: norm_content,
            acf_path: norm_acf,
            priority,
            source_label,
        });
    }
}

/// Derive ordered Workshop content directory candidates from `custom_path`, `exe_dir`,
/// discovered `libraryfolders.vdf` paths, and default Steam roots.
pub fn derive_workshop_candidates(
    env: &SteamEnv,
    libraries: &[SteamLibrary],
) -> Vec<WorkshopRootCandidate> {
    let w = env.is_windows;
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();

    // Priority 0: explicit workshop.path override
    if !env.custom_path.trim().is_empty() {
        let norm = normalize_path(&env.custom_path, w);
        let bn = base_name(&norm);
        let p_bn = parent_dir(&norm, w)
            .map(|p| base_name(&p).to_string())
            .unwrap_or_default();
        if bn == NWN_APP_ID && p_bn.eq_ignore_ascii_case("content") {
            let acf = join_path(&norm, "../../appworkshop_704450.acf", w);
            push_candidate(&mut out, &mut seen, w, norm, acf, 0, "custom");
        } else if bn.eq_ignore_ascii_case("workshop") {
            let content = join_path(&norm, "content/704450", w);
            let acf = join_path(&norm, "appworkshop_704450.acf", w);
            push_candidate(&mut out, &mut seen, w, content, acf, 0, "custom");
        } else if bn.eq_ignore_ascii_case("steamapps") {
            let content = join_path(&norm, "workshop/content/704450", w);
            let acf = join_path(&norm, "workshop/appworkshop_704450.acf", w);
            push_candidate(&mut out, &mut seen, w, content, acf, 0, "custom");
        } else {
            // Try as direct content root first, then as a Steam library root.
            let acf_direct = join_path(&norm, "../../appworkshop_704450.acf", w);
            push_candidate(&mut out, &mut seen, w, norm.clone(), acf_direct, 0, "custom");
            let content = join_path(&norm, "steamapps/workshop/content/704450", w);
            let acf = join_path(&norm, "steamapps/workshop/appworkshop_704450.acf", w);
            push_candidate(&mut out, &mut seen, w, content, acf, 0, "custom-steam");
        }
    }

    // Priority 1: relative to running client binary (handles Proton Z:\, secondary drives, Deck SD cards)
    if !env.exe_dir.trim().is_empty() {
        for rel_steamapps in [
            "../../../../", // <lib>/steamapps/common/Neverwinter Nights/bin/<os>/
            "../../../",    // <lib>/steamapps/common/Neverwinter Nights/bin/
            "../../",       // <lib>/steamapps/common/Neverwinter Nights/
            "steamapps/",
        ] {
            let sa = join_path(&env.exe_dir, rel_steamapps, w);
            if base_name(&sa).eq_ignore_ascii_case("steamapps") {
                let content = join_path(&sa, "workshop/content/704450", w);
                let acf = join_path(&sa, "workshop/appworkshop_704450.acf", w);
                push_candidate(&mut out, &mut seen, w, content, acf, 1, "exe-relative");
            }
        }
    }

    // Priority 2: Steam libraries explicitly listing app 704450
    for lib in libraries.iter().filter(|l| l.has_nwn) {
        let content = join_path(&lib.path, "steamapps/workshop/content/704450", w);
        let acf = join_path(&lib.path, "steamapps/workshop/appworkshop_704450.acf", w);
        push_candidate(&mut out, &mut seen, w, content, acf, 2, "library-704450");
    }

    // Priority 3: other libraries from libraryfolders.vdf
    for lib in libraries.iter().filter(|l| !l.has_nwn) {
        let content = join_path(&lib.path, "steamapps/workshop/content/704450", w);
        let acf = join_path(&lib.path, "steamapps/workshop/appworkshop_704450.acf", w);
        push_candidate(&mut out, &mut seen, w, content, acf, 3, "library");
    }

    // Priority 4: standard Steam install roots even if libraryfolders.vdf is absent
    for root in candidate_steam_roots(env) {
        let content = join_path(&root, "steamapps/workshop/content/704450", w);
        let acf = join_path(&root, "steamapps/workshop/appworkshop_704450.acf", w);
        push_candidate(&mut out, &mut seen, w, content, acf, 4, "default-root");
    }

    out
}

/// True when `exe_dir` lies inside a Steam library (`.../steamapps/...`).
pub fn is_steam_exe_dir(exe_dir: &str) -> bool {
    exe_dir
        .split(['/', '\\'])
        .any(|seg| seg.eq_ignore_ascii_case("steamapps"))
}

/// Session-gated Workshop candidate derivation:
/// - When running a Steam install (or a live Steam session), auto-discovers all Workshop roots as
///   in [`derive_workshop_candidates`].
/// - On non-Steam installs (GOG, Beamdog), skips automatic Steam registry/library discovery so
///   non-Steam installs never silently inherit another install's Steam Workshop subscriptions.
///   An explicit `workshop.path` still works (priority 0 candidates only).
pub fn derive_workshop_candidates_for_session(
    env: &SteamEnv,
    libraries: &[SteamLibrary],
    steam_install: bool,
) -> Vec<WorkshopRootCandidate> {
    if steam_install {
        return derive_workshop_candidates(env, libraries);
    }
    if env.custom_path.trim().is_empty() {
        return Vec::new();
    }
    let custom_only = SteamEnv {
        is_windows: env.is_windows,
        custom_path: env.custom_path.clone(),
        ..SteamEnv::default()
    };
    derive_workshop_candidates(&custom_only, &[])
        .into_iter()
        .filter(|c| c.priority == 0)
        .collect()
}

/// Precedence mode between local `override/` and enabled Workshop mods.
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum PriorityMode {
    #[default]
    BelowOverride = 0,
    AboveOverride = 1,
}

impl PriorityMode {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::AboveOverride,
            _ => Self::BelowOverride,
        }
    }
}

/// Origin of a Workshop mod entry.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ModSource {
    Subscribed = 0,
    DirectoryScan = 1,
    OrphanOnDisk = 2,
}

/// Resolution source for a mod's display title.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TitleSource {
    Fallback = 0,
    LocalHint = 1,
    Steam = 2,
    Custom = 3,
    Manifest = 4,
}

/// Persisted user choices and cached metadata stored in `cx-workshop.cfg`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkshopUserConfig {
    /// Ordered mod IDs (highest priority first).
    pub order: Vec<u64>,
    /// Explicitly disabled mod IDs.
    pub disabled: BTreeSet<u64>,
    /// User-supplied custom mod titles (`[titles]`).
    pub titles: BTreeMap<u64, String>,
    /// Auto-cached mod titles from Steam Web API or Steam client (`[steam_titles]`).
    pub steam_titles: BTreeMap<u64, String>,
    /// Auto-cached mod descriptions (`[steam_descs]`, newline-escaped).
    pub steam_descs: BTreeMap<u64, String>,
    /// Auto-cached mod tags (`[steam_tags]`, comma-joined).
    pub steam_tags: BTreeMap<u64, String>,
}

fn escape_cfg_value(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            _ => out.push(c),
        }
    }
    out
}

fn unescape_cfg_value(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Parse `cx-workshop.cfg` (`[order]`, `[disabled]`, `[titles]`, `[steam_titles]`, `[steam_descs]`, `[steam_tags]`).
pub fn parse_workshop_cfg(bytes: &[u8]) -> WorkshopUserConfig {
    let mut cfg = WorkshopUserConfig::default();
    let text = String::from_utf8_lossy(bytes);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    #[derive(Copy, Clone, Eq, PartialEq)]
    enum Section {
        None,
        Order,
        Disabled,
        Titles,
        SteamTitles,
        SteamDescs,
        SteamTags,
    }
    let mut sec = Section::None;
    let mut seen_order = BTreeSet::new();

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            let hdr = line[1..line.len() - 1].trim();
            sec = if hdr.eq_ignore_ascii_case("order") {
                Section::Order
            } else if hdr.eq_ignore_ascii_case("disabled") {
                Section::Disabled
            } else if hdr.eq_ignore_ascii_case("titles") {
                Section::Titles
            } else if hdr.eq_ignore_ascii_case("steam_titles") {
                Section::SteamTitles
            } else if hdr.eq_ignore_ascii_case("steam_descs") {
                Section::SteamDescs
            } else if hdr.eq_ignore_ascii_case("steam_tags") {
                Section::SteamTags
            } else {
                Section::None
            };
            continue;
        }
        match sec {
            Section::Order => {
                if let Some(id) = parse_u64_ascii(line)
                    && seen_order.insert(id)
                {
                    cfg.order.push(id);
                }
            }
            Section::Disabled => {
                if let Some(id) = parse_u64_ascii(line) {
                    cfg.disabled.insert(id);
                }
            }
            Section::Titles | Section::SteamTitles | Section::SteamTags => {
                if let Some((k, v)) = line.split_once('=')
                    && let Some(id) = parse_u64_ascii(k)
                {
                    let val = unescape_cfg_value(v.trim());
                    let clean = val.trim();
                    if !clean.is_empty() {
                        match sec {
                            Section::Titles => {
                                cfg.titles.insert(id, clean.to_string());
                            }
                            Section::SteamTitles => {
                                cfg.steam_titles.insert(id, clean.to_string());
                            }
                            Section::SteamTags => {
                                cfg.steam_tags.insert(id, clean.to_string());
                            }
                            _ => {}
                        }
                    }
                }
            }
            Section::SteamDescs => {
                if let Some((k, v)) = line.split_once('=')
                    && let Some(id) = parse_u64_ascii(k)
                {
                    let desc = unescape_cfg_value(v.trim());
                    let trimmed = desc.trim();
                    if !trimmed.is_empty() {
                        cfg.steam_descs.insert(id, trimmed.to_string());
                    }
                }
            }
            Section::None => {}
        }
    }
    cfg
}

/// Serialize `cx-workshop.cfg` deterministically.
pub fn format_workshop_cfg(cfg: &WorkshopUserConfig) -> Vec<u8> {
    let mut out = String::from(
        "# CX Steam Workshop load order, disabled state, and cached Steam metadata (edited via Workshop manager or offline).\n\
         # Under [order], mods listed first have highest priority when files overlap.\n\n",
    );
    out.push_str("[order]\n");
    for id in &cfg.order {
        out.push_str(&format!("{id}\n"));
    }
    out.push_str("\n[disabled]\n");
    for id in &cfg.disabled {
        out.push_str(&format!("{id}\n"));
    }
    out.push_str("\n[titles]\n");
    for (id, title) in &cfg.titles {
        let clean = title.replace(['\r', '\n'], " ");
        let clean = clean.trim();
        if !clean.is_empty() {
            out.push_str(&format!("{id} = {}\n", escape_cfg_value(clean)));
        }
    }
    if !cfg.steam_titles.is_empty() {
        out.push_str("\n[steam_titles]\n");
        for (id, title) in &cfg.steam_titles {
            let clean = title.replace(['\r', '\n'], " ");
            let clean = clean.trim();
            if !clean.is_empty() {
                out.push_str(&format!("{id} = {}\n", escape_cfg_value(clean)));
            }
        }
    }
    if !cfg.steam_descs.is_empty() {
        out.push_str("\n[steam_descs]\n");
        for (id, desc) in &cfg.steam_descs {
            let trimmed = desc.trim();
            if !trimmed.is_empty() {
                out.push_str(&format!("{id} = {}\n", escape_cfg_value(trimmed)));
            }
        }
    }
    if !cfg.steam_tags.is_empty() {
        out.push_str("\n[steam_tags]\n");
        for (id, tags) in &cfg.steam_tags {
            let clean = tags.replace(['\r', '\n'], " ");
            let clean = clean.trim();
            if !clean.is_empty() {
                out.push_str(&format!("{id} = {}\n", escape_cfg_value(clean)));
            }
        }
    }
    out.into_bytes()
}

pub fn toggle_mod(cfg: &mut WorkshopUserConfig, mod_id: u64, enabled: bool) -> bool {
    if enabled {
        cfg.disabled.remove(&mod_id)
    } else {
        cfg.disabled.insert(mod_id)
    }
}

fn sync_order_with_visible(cfg: &mut WorkshopUserConfig, visible_order: &[u64]) {
    let mut merged = Vec::with_capacity(visible_order.len() + cfg.order.len());
    let mut seen = BTreeSet::new();
    for &id in visible_order {
        if seen.insert(id) {
            merged.push(id);
        }
    }
    for &id in &cfg.order {
        if seen.insert(id) {
            merged.push(id);
        }
    }
    cfg.order = merged;
}

pub fn move_mod_to(
    cfg: &mut WorkshopUserConfig,
    mod_id: u64,
    new_visible_idx: usize,
    visible_order: &[u64],
) -> bool {
    let Some(cur_vis) = visible_order.iter().position(|&id| id == mod_id) else {
        return false;
    };
    let mut reordered: Vec<u64> = visible_order.to_vec();
    let clamped = new_visible_idx.min(reordered.len().saturating_sub(1));
    if clamped == cur_vis {
        return false;
    }
    let item = reordered.remove(cur_vis);
    reordered.insert(clamped, item);
    sync_order_with_visible(cfg, &reordered);
    true
}

pub fn move_mod(
    cfg: &mut WorkshopUserConfig,
    mod_id: u64,
    delta: i32,
    visible_order: &[u64],
) -> bool {
    let Some(cur) = visible_order.iter().position(|&id| id == mod_id) else {
        return false;
    };
    let max_idx = visible_order.len().saturating_sub(1).min(i64::MAX as usize) as i64;
    let target = (cur as i64)
        .saturating_add(delta as i64)
        .clamp(0, max_idx) as usize;
    move_mod_to(cfg, mod_id, target, visible_order)
}

/// Enable `mod_id` and place it at `target_active_idx` (post-removal index inside `active_order`).
pub fn activate_mod_at(
    cfg: &mut WorkshopUserConfig,
    mod_id: u64,
    target_active_idx: usize,
    active_order: &[u64],
) -> bool {
    let was_disabled = cfg.disabled.remove(&mod_id);
    let prev_order = cfg.order.clone();
    let mut next_active = Vec::with_capacity(active_order.len() + 1);
    for &id in active_order {
        if id != mod_id {
            next_active.push(id);
        }
    }
    let insert_at = target_active_idx.min(next_active.len());
    next_active.insert(insert_at, mod_id);
    sync_order_with_visible(cfg, &next_active);
    was_disabled || cfg.order != prev_order
}

/// Enable or disable every mod ID in `eligible_ids`.
pub fn set_all_enabled(
    cfg: &mut WorkshopUserConfig,
    eligible_ids: &[u64],
    enabled: bool,
) -> bool {
    let mut changed = false;
    for &id in eligible_ids {
        if enabled {
            if cfg.disabled.remove(&id) {
                changed = true;
            }
        } else if cfg.disabled.insert(id) {
            changed = true;
        }
    }
    changed
}

/// Set or clear a custom user title (`title.trim().is_empty()` removes the override so Steam title applies).
pub fn set_title(cfg: &mut WorkshopUserConfig, mod_id: u64, title: &str) -> bool {
    let clean: String = title
        .chars()
        .map(|c| if c == '\r' || c == '\n' { ' ' } else { c })
        .collect();
    let clean = clean.trim();
    if clean.is_empty() {
        return cfg.titles.remove(&mod_id).is_some();
    }
    if cfg.titles.get(&mod_id).map(|s| s.as_str()) == Some(clean) {
        return false;
    }
    cfg.titles.insert(mod_id, clean.to_string());
    true
}

pub fn set_steam_meta(cfg: &mut WorkshopUserConfig, meta: &SteamItemMeta) -> bool {
    let mut changed = false;
    let title: String = meta
        .title
        .chars()
        .map(|c| if c == '\r' || c == '\n' { ' ' } else { c })
        .collect();
    let title = title.trim();
    if !title.is_empty()
        && cfg.steam_titles.get(&meta.id).map(|s| s.as_str()) != Some(title)
    {
        cfg.steam_titles.insert(meta.id, title.to_string());
        changed = true;
    }
    let desc = meta.description.trim();
    if !desc.is_empty()
        && cfg.steam_descs.get(&meta.id).map(|s| s.as_str()) != Some(desc)
    {
        cfg.steam_descs.insert(meta.id, desc.to_string());
        changed = true;
    }
    let tags: String = meta
        .tags
        .chars()
        .map(|c| if c == '\r' || c == '\n' { ' ' } else { c })
        .collect();
    let tags = tags.trim();
    if !tags.is_empty()
        && cfg.steam_tags.get(&meta.id).map(|s| s.as_str()) != Some(tags)
    {
        cfg.steam_tags.insert(meta.id, tags.to_string());
        changed = true;
    }
    changed
}

pub fn reset_defaults(cfg: &mut WorkshopUserConfig) {
    cfg.order.clear();
    cfg.disabled.clear();
}

/// NWN:EE resource alias directories supported inside Workshop items.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AliasBucket {
    Override = 0,
    Portraits = 1,
    Hak = 2,
    Modules = 3,
    Tlk = 4,
    Music = 5,
    Ambient = 6,
    Movies = 7,
    Nwm = 8,
    LocalVault = 9,
    DmVault = 10,
    ServerVault = 11,
    Development = 12,
    Erf = 13,
    Database = 14,
}

impl AliasBucket {
    pub const ALL: [Self; 15] = [
        Self::Override,
        Self::Portraits,
        Self::Hak,
        Self::Modules,
        Self::Tlk,
        Self::Music,
        Self::Ambient,
        Self::Movies,
        Self::Nwm,
        Self::LocalVault,
        Self::DmVault,
        Self::ServerVault,
        Self::Development,
        Self::Erf,
        Self::Database,
    ];

    pub fn from_alias(alias_no_colon: &str) -> Option<Self> {
        let a = alias_no_colon.trim();
        if a.eq_ignore_ascii_case("OVERRIDE") {
            Some(Self::Override)
        } else if a.eq_ignore_ascii_case("PORTRAITS") {
            Some(Self::Portraits)
        } else if a.eq_ignore_ascii_case("HAK") {
            Some(Self::Hak)
        } else if a.eq_ignore_ascii_case("MODULES") {
            Some(Self::Modules)
        } else if a.eq_ignore_ascii_case("TLK") {
            Some(Self::Tlk)
        } else if a.eq_ignore_ascii_case("MUSIC") {
            Some(Self::Music)
        } else if a.eq_ignore_ascii_case("AMBIENT") {
            Some(Self::Ambient)
        } else if a.eq_ignore_ascii_case("MOVIES") {
            Some(Self::Movies)
        } else if a.eq_ignore_ascii_case("NWM") {
            Some(Self::Nwm)
        } else if a.eq_ignore_ascii_case("LOCALVAULT") {
            Some(Self::LocalVault)
        } else if a.eq_ignore_ascii_case("DMVAULT") {
            Some(Self::DmVault)
        } else if a.eq_ignore_ascii_case("SERVERVAULT") {
            Some(Self::ServerVault)
        } else if a.eq_ignore_ascii_case("DEVELOPMENT") {
            Some(Self::Development)
        } else if a.eq_ignore_ascii_case("ERF") {
            Some(Self::Erf)
        } else if a.eq_ignore_ascii_case("DATABASE") {
            Some(Self::Database)
        } else {
            None
        }
    }

    pub fn from_subdir_name(dir_name: &str) -> Option<Self> {
        Self::from_alias(dir_name)
    }

    pub const fn as_alias(self) -> &'static str {
        match self {
            Self::Override => "OVERRIDE",
            Self::Portraits => "PORTRAITS",
            Self::Hak => "HAK",
            Self::Modules => "MODULES",
            Self::Tlk => "TLK",
            Self::Music => "MUSIC",
            Self::Ambient => "AMBIENT",
            Self::Movies => "MOVIES",
            Self::Nwm => "NWM",
            Self::LocalVault => "LOCALVAULT",
            Self::DmVault => "DMVAULT",
            Self::ServerVault => "SERVERVAULT",
            Self::Development => "DEVELOPMENT",
            Self::Erf => "ERF",
            Self::Database => "DATABASE",
        }
    }

    pub const fn as_label(self) -> &'static str {
        match self {
            Self::Override => "override",
            Self::Portraits => "portraits",
            Self::Hak => "hak",
            Self::Modules => "modules",
            Self::Tlk => "tlk",
            Self::Music => "music",
            Self::Ambient => "ambient",
            Self::Movies => "movies",
            Self::Nwm => "nwm",
            Self::LocalVault => "localvault",
            Self::DmVault => "dmvault",
            Self::ServerVault => "servervault",
            Self::Development => "development",
            Self::Erf => "erf",
            Self::Database => "database",
        }
    }

    pub const fn bit_mask(self) -> u16 {
        1u16 << (self as u8)
    }

    pub fn from_u8(v: u8) -> Option<Self> {
        Self::ALL.get(v as usize).copied()
    }
}

/// Format bitmask of buckets into a short comma-separated label (`"override, tlk"`).
pub fn format_buckets_summary(mask: u16) -> String {
    let mut parts = Vec::new();
    for b in AliasBucket::ALL {
        if (mask & b.bit_mask()) != 0 {
            parts.push(b.as_label());
        }
    }
    parts.join(", ")
}

/// Priority tier in NWN:EE's search path (`Development > Server NWSync/HAK > Override`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum ModTier {
    #[default]
    Override = 0,
    Development = 1,
}

impl ModTier {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Development,
            _ => Self::Override,
        }
    }

    pub const fn as_label(self) -> &'static str {
        match self {
            Self::Override => "override",
            Self::Development => "development",
        }
    }
}

/// Specific source category of a managed mod/package.
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum ModSourceKind {
    #[default]
    WorkshopAcf = 0,
    WorkshopScan = 1,
    WorkshopOrphan = 2,
    LocalOverrideFolder = 3,
    LocalModsFolder = 4,
    LocalModsArchive = 5,
    DevFolder = 6,
    DevArchive = 7,
    LinkedOverride = 8,
    LinkedDev = 9,
    Separator = 10,
    UserPatchArchive = 11,
}

impl ModSourceKind {
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::WorkshopAcf,
            1 => Self::WorkshopScan,
            2 => Self::WorkshopOrphan,
            3 => Self::LocalOverrideFolder,
            4 => Self::LocalModsFolder,
            5 => Self::LocalModsArchive,
            6 => Self::DevFolder,
            7 => Self::DevArchive,
            8 => Self::LinkedOverride,
            9 => Self::LinkedDev,
            10 => Self::Separator,
            11 => Self::UserPatchArchive,
            _ => Self::LocalModsFolder,
        }
    }

    pub const fn default_tier(self) -> ModTier {
        match self {
            Self::DevFolder | Self::DevArchive | Self::LinkedDev => ModTier::Development,
            _ => ModTier::Override,
        }
    }

    pub const fn is_archive(self) -> bool {
        matches!(
            self,
            Self::LocalModsArchive | Self::DevArchive | Self::UserPatchArchive
        )
    }

    pub const fn is_orphan(self) -> bool {
        matches!(self, Self::WorkshopOrphan)
    }

    pub const fn is_separator(self) -> bool {
        matches!(self, Self::Separator)
    }

    pub const fn badge(self) -> &'static str {
        match self {
            Self::WorkshopAcf | Self::WorkshopScan | Self::WorkshopOrphan => "WS",
            Self::LocalOverrideFolder => "OVR",
            Self::LocalModsFolder => "MOD",
            Self::LocalModsArchive | Self::DevArchive => "HAK",
            Self::DevFolder => "DEV",
            Self::LinkedOverride | Self::LinkedDev => "LNK",
            Self::Separator => "SEP",
            Self::UserPatchArchive => "PATCH",
        }
    }
}

/// Archive container probe order matching NWN:EE's `CExoKeyTable::AddEncapsulatedContents`:
/// `(extension_lower, res_type, expected_header_magic)`.
pub const USERPATCH_PROBE_EXTS: &[(&str, u16, &[u8; 4])] = &[
    ("nwm", 2062, b"MOD "),
    ("mod", 2011, b"MOD "),
    ("sav", 2057, b"MOD "),
    ("erf", 9997, b"ERF "),
    ("hak", 2061, b"HAK "),
];

/// One consecutive `PatchFileNNN` entry parsed from `<userdir>/userpatch.ini` (`[Patch]`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserPatchEntry {
    pub index: u32,
    pub raw_value: String,
}

/// Parsed `<userdir>/userpatch.ini` `[Patch]` section.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UserPatchIni {
    /// Consecutive `PatchFile000..` entries stopping at the first missing/empty index (matching NWN:EE).
    pub entries: Vec<UserPatchEntry>,
    /// Higher-numbered `PatchFileNNN` entries skipped due to a numbering gap (surfaced as warnings).
    pub skipped_after_gap: Vec<UserPatchEntry>,
    /// First missing index that stopped the consecutive scan when `skipped_after_gap` is non-empty.
    pub first_gap_index: Option<u32>,
}

fn unquote_ini_value(raw: &str) -> &str {
    let trimmed = raw.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        &trimmed[1..trimmed.len() - 1]
    } else {
        trimmed
    }
}

fn parse_patch_file_index(key: &str) -> Option<u32> {
    let prefix = key.get(..9)?;
    if !prefix.eq_ignore_ascii_case("PatchFile") {
        return None;
    }
    let digits = &key[9..];
    if digits.len() < 3 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let idx = digits.parse::<u32>().ok()?;
    // NWN:EE formats keys with "%s%03i" ("PatchFile000".."PatchFile999", "PatchFile1000"...).
    if format!("{idx:03}") == digits {
        Some(idx)
    } else {
        None
    }
}

/// Parse `<userdir>/userpatch.ini` `[Patch]` `PatchFile000..` entries matching NWN:EE's consecutive scan.
pub fn parse_userpatch_ini(bytes: &[u8]) -> UserPatchIni {
    let text = String::from_utf8_lossy(bytes);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let mut in_patch = false;
    let mut raw_map: BTreeMap<u32, String> = BTreeMap::new();

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix('[') {
            if let Some(close) = rest.find(']') {
                let sec = rest[..close].trim();
                in_patch = sec.eq_ignore_ascii_case("Patch");
            }
            continue;
        }
        if !in_patch {
            continue;
        }
        let Some((k_raw, v_raw)) = line.split_once('=') else {
            continue;
        };
        let key = k_raw.trim();
        if let Some(idx) = parse_patch_file_index(key) {
            let val = unquote_ini_value(v_raw);
            raw_map.entry(idx).or_insert_with(|| val.to_string());
        }
    }

    let mut out = UserPatchIni::default();
    let mut stop_idx = 0u32;
    loop {
        match raw_map.get(&stop_idx) {
            Some(v) if !v.is_empty() => {
                out.entries.push(UserPatchEntry {
                    index: stop_idx,
                    raw_value: v.clone(),
                });
                let Some(next) = stop_idx.checked_add(1) else {
                    return out;
                };
                stop_idx = next;
            }
            _ => break,
        }
    }

    for (&idx, val) in &raw_map {
        if idx > stop_idx && !val.is_empty() {
            if out.first_gap_index.is_none() {
                out.first_gap_index = Some(stop_idx);
            }
            out.skipped_after_gap.push(UserPatchEntry {
                index: idx,
                raw_value: val.clone(),
            });
        }
    }
    out
}

/// Read an entry from `<userdir>/nwn.ini` `[Alias]` (fallback when `CExoAliasList::GetAliasPath` is unavailable).
pub fn parse_nwn_ini_alias(bytes: &[u8], alias_key: &str) -> Option<String> {
    let text = String::from_utf8_lossy(bytes);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let mut in_alias = false;
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix('[') {
            if let Some(close) = rest.find(']') {
                let sec = rest[..close].trim();
                in_alias = sec.eq_ignore_ascii_case("Alias");
            }
            continue;
        }
        if !in_alias {
            continue;
        }
        if let Some((k_raw, v_raw)) = line.split_once('=')
            && k_raw.trim().eq_ignore_ascii_case(alias_key)
        {
            let val = unquote_ini_value(v_raw);
            if !val.is_empty() {
                return Some(val.to_string());
            }
            return None;
        }
    }
    None
}

/// Resolve an `[Alias]` directory value from `nwn.ini` relative to `user_dir` (or absolute).
pub fn resolve_nwn_ini_alias_dir(user_dir: &str, raw_alias_val: &str, is_windows: bool) -> Option<String> {
    let v = raw_alias_val.trim();
    if v.is_empty() || v.as_bytes().contains(&0) {
        return None;
    }
    let b = v.as_bytes();
    let is_abs = if is_windows {
        (b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':')
            || v.starts_with("\\\\")
            || v.starts_with("//")
    } else {
        v.starts_with('/')
    };
    let resolved = if is_abs {
        normalize_path(v, is_windows)
    } else if !is_windows && v.contains('\\') {
        let swapped = v.replace('\\', "/");
        join_path(user_dir, &swapped, false)
    } else {
        join_path(user_dir, v, is_windows)
    };
    if resolved.is_empty() {
        None
    } else {
        Some(resolved)
    }
}

/// Reject empty, NUL-containing, UNC/device, or drive-rooted `userpatch.ini` values that cannot safely join `PATCH:`.
pub fn is_unsafe_userpatch_value(raw_val: &str) -> bool {
    let v = raw_val.trim();
    if v.is_empty() || v.as_bytes().contains(&0) {
        return true;
    }
    let b = v.as_bytes();
    if (b.len() >= 2
        && matches!(
            (b[0], b[1]),
            (b'/', b'/') | (b'\\', b'\\') | (b'/', b'\\') | (b'\\', b'/')
        ))
        || v.starts_with(r"\??\")
    {
        return true;
    }
    b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
}

/// True when `uid` identifies a user-created mod-list section separator (`sep_ovr:*` or `sep_dev:*`).
pub fn is_separator_uid(uid: &str) -> bool {
    uid.starts_with("sep_ovr:") || uid.starts_with("sep_dev:")
}

/// Stable non-zero FNV-1a 64-bit hash for a mod UID (`0` reserved for stock local directories).
pub fn mod_uid_hash(uid: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in uid.as_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    if h == 0 { 1 } else { h }
}

/// Normalize a folder or archive filename into a clean lowercase slug safe for UIDs and config keys.
pub fn slugify_folder_name(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.trim().chars() {
        let low = ch.to_ascii_lowercase();
        if matches!(
            low,
            ':' | '=' | '/' | '\\' | '\r' | '\n' | '\t' | ',' | ';' | '|' | '[' | ']' | '#'
        ) {
            out.push('_');
        } else if low.is_control() {
            continue;
        } else {
            out.push(low);
        }
    }
    let trimmed = out.trim_matches(|c: char| c == '_' || c.is_whitespace());
    if trimmed.is_empty() {
        String::from("mod")
    } else {
        trimmed.to_string()
    }
}

fn truncate_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut n = max_bytes;
    while n > 0 && !s.is_char_boundary(n) {
        n -= 1;
    }
    &s[..n]
}

fn sanitize_alias_stem(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' || ch == '.' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        String::from("archive")
    } else {
        out
    }
}

fn parse_hex_u64(s: &str) -> Option<u64> {
    if s.is_empty() || s.len() > 16 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u64::from_str_radix(s, 16).ok()
}

/// Decoded CX-managed ResMan alias prefix.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ParsedModAlias {
    Workshop(u64),
    OverrideHash(u64),
    DevHash(u64),
    ArchiveHash(u64),
}

/// Parse `"CXWS_<id>"` alias name (without colon, ASCII case-insensitive prefix).
pub fn parse_cxws_alias(alias_no_colon: &str) -> Option<u64> {
    let prefix = alias_no_colon.get(..5)?;
    if !prefix.eq_ignore_ascii_case("CXWS_") {
        return None;
    }
    let rest = &alias_no_colon[5..];
    if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    rest.parse::<u64>().ok()
}

/// Parse any CX mod alias (`CXWS_<u64>`, `CXMP_<16hex>`, `CXDV_<16hex>`, `CXAR_<16hex>`).
pub fn parse_mod_alias(alias_no_colon: &str) -> Option<ParsedModAlias> {
    if let Some(id) = parse_cxws_alias(alias_no_colon) {
        return Some(ParsedModAlias::Workshop(id));
    }
    if let Some(prefix) = alias_no_colon.get(..5) {
        let rest = &alias_no_colon[5..];
        if prefix.eq_ignore_ascii_case("CXMP_") {
            return parse_hex_u64(rest).map(ParsedModAlias::OverrideHash);
        }
        if prefix.eq_ignore_ascii_case("CXDV_") {
            return parse_hex_u64(rest).map(ParsedModAlias::DevHash);
        }
        if prefix.eq_ignore_ascii_case("CXAR_") {
            return parse_hex_u64(rest).map(ParsedModAlias::ArchiveHash);
        }
    }
    None
}

/// Compute `(alias_key_no_colon, full_mount_string)` for a package directory or archive.
pub fn make_mount_alias(
    tier: ModTier,
    steam_id: u64,
    uid_hash: u64,
    is_archive: bool,
    archive_stem: &str,
) -> (String, String) {
    if is_archive {
        let key = format!("CXAR_{uid_hash:016x}");
        let stem = sanitize_alias_stem(archive_stem);
        let full = format!("{key}:{stem}");
        return (key, full);
    }
    if tier == ModTier::Override && steam_id > 0 {
        let key = format!("CXWS_{steam_id}");
        let full = format!("{key}:");
        return (key, full);
    }
    let key = match tier {
        ModTier::Override => format!("CXMP_{uid_hash:016x}"),
        ModTier::Development => format!("CXDV_{uid_hash:016x}"),
    };
    let full = format!("{key}:");
    (key, full)
}

/// Split filename (optional directories already ignored) into ASCII lowercase `(stem, ext)`.
pub fn split_stem_ext_lower(filename: &str) -> Option<(String, String)> {
    let leaf = base_name(filename).trim();
    let (stem, ext) = leaf.rsplit_once('.')?;
    let stem = stem.trim();
    let ext = ext.trim();
    if stem.is_empty() || ext.is_empty() {
        return None;
    }
    Some((stem.to_ascii_lowercase(), ext.to_ascii_lowercase()))
}

/// True for vanilla NWN `.shd` overrides (`stem` does not start with `cx_`).
pub fn is_vanilla_shader(stem_lower: &str, ext_lower: &str) -> bool {
    ext_lower.eq_ignore_ascii_case("shd") && !stem_lower.starts_with("cx_")
}

/// True for extensions belonging to NWN:EE resource files (used to spot misplaced root files).
/// Excludes non-game files routinely left in mod roots by Steam Workshop uploaders (`jpg`, `png`, `bmp`, `ico`, `cur`, `html`, `css`).
pub fn is_known_nwn_resource_ext(ext_lower: &str) -> bool {
    matches!(
        ext_lower,
        "mdl"
            | "dds"
            | "tga"
            | "mtr"
            | "plt"
            | "2da"
            | "txi"
            | "wok"
            | "pwk"
            | "dwk"
            | "set"
            | "uti"
            | "utc"
            | "utp"
            | "utd"
            | "ute"
            | "utt"
            | "utm"
            | "uts"
            | "utw"
            | "dlg"
            | "ncs"
            | "nss"
            | "ndb"
            | "wav"
            | "bmu"
            | "ogg"
            | "mp3"
            | "bik"
            | "wbm"
            | "shd"
            | "ttf"
            | "otf"
            | "ktx"
            | "caf"
            | "ssf"
            | "tlk"
            | "hak"
            | "mod"
            | "erf"
            | "nwm"
            | "bic"
            | "gui"
            | "ltr"
            | "are"
            | "git"
            | "gic"
            | "ifo"
            | "fac"
            | "jrl"
            | "ptm"
            | "ptt"
            | "fnt"
            | "wfx"
            | "vfx"
    )
}

/// True for resource extensions valid inside mod content buckets (`override/`, `development/`, etc.).
/// Extends [`is_known_nwn_resource_ext`] with UI/image/shader/font formats whose loose thumbnails are still
/// ignored at the package root (`png`, `bmp`, `jpg`, `4pc`, `tml`, `glsl`, `otf`).
pub fn is_bucket_nwn_resource_ext(ext_lower: &str) -> bool {
    is_known_nwn_resource_ext(ext_lower)
        || matches!(
            ext_lower,
            "png"
                | "bmp"
                | "jpg"
                | "4pc"
                | "tml"
                | "glsl"
                | "jui"
                | "lua"
                | "sql"
                | "sq3"
                | "cdb"
                | "lod"
                | "gif"
                | "itp"
                | "dft"
                | "gff"
                | "ini"
                | "txt"
                | "dat"
                | "xbc"
                | "sav"
                | "css"
                | "ccs"
                | "mve"
                | "mpg"
                | "res"
                | "plh"
                | "tex"
                | "thg"
                | "slt"
        )
}

/// True when a file sitting directly in a Workshop mod root is an actual NWN game asset
/// (and therefore misplaced outside `override/`, `portraits/`, etc.).
pub fn is_misplaced_root_nwn_file(filename: &str) -> bool {
    split_stem_ext_lower(filename).is_some_and(|(_, ext_lower)| is_known_nwn_resource_ext(&ext_lower))
}

/// Parsed metadata item from Steam's `ISteamRemoteStorage/GetPublishedFileDetails/v1/` API.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SteamItemMeta {
    pub id: u64,
    pub title: String,
    pub description: String,
    pub tags: String,
    pub time_updated: u64,
}

/// Build `application/x-www-form-urlencoded` body for `ISteamRemoteStorage/GetPublishedFileDetails/v1/`.
pub fn build_steam_details_form_body(ids: &[u64]) -> String {
    let mut body = format!("itemcount={}", ids.len());
    for (i, id) in ids.iter().enumerate() {
        body.push_str(&format!("&publishedfileids[{i}]={id}"));
    }
    body
}

const MAX_DESC_BYTES: usize = 1200;

fn is_bbcode_block_close(tag_lower: &str) -> bool {
    matches!(
        tag_lower,
        "/h1"
            | "/h2"
            | "/h3"
            | "/h4"
            | "/h5"
            | "/h6"
            | "/p"
            | "/list"
            | "/olist"
            | "/quote"
            | "/code"
            | "/td"
            | "/tr"
            | "/table"
            | "hr"
            | "/hr"
    )
}

fn is_steam_bbcode_tag(inner: &str) -> Option<(bool, bool)> {
    if inner == "*" {
        return Some((true, false));
    }
    let head = inner.split(['=', ' ']).next().unwrap_or("");
    if head.is_empty() {
        return None;
    }
    let lower = head.to_ascii_lowercase();
    let known = matches!(
        lower.as_str(),
        "b" | "/b"
            | "i"
            | "/i"
            | "u"
            | "/u"
            | "h1"
            | "/h1"
            | "h2"
            | "/h2"
            | "h3"
            | "/h3"
            | "h4"
            | "/h4"
            | "h5"
            | "/h5"
            | "h6"
            | "/h6"
            | "strike"
            | "/strike"
            | "spoiler"
            | "/spoiler"
            | "list"
            | "/list"
            | "olist"
            | "/olist"
            | "url"
            | "/url"
            | "img"
            | "/img"
            | "code"
            | "/code"
            | "quote"
            | "/quote"
            | "noparse"
            | "/noparse"
            | "p"
            | "/p"
            | "hr"
            | "/hr"
            | "table"
            | "/table"
            | "tr"
            | "/tr"
            | "th"
            | "/th"
            | "td"
            | "/td"
            | "previewyoutube"
            | "/previewyoutube"
    );
    if !known {
        return None;
    }
    Some((false, is_bbcode_block_close(&lower)))
}

/// Most raw description bytes cleaned: far above the shown cap, and it bounds the strip pass on a hostile 4 MiB body.
const MAX_RAW_DESC_BYTES: usize = 64 * 1024;
/// Longest BBCode tag body looked for after a `[`, in bytes (the scan stops there instead of at the text's end).
const MAX_BBCODE_TAG_BYTES: usize = 256;

/// Convert Steam Workshop BBCode description into compact plain text capped at `max_bytes`.
pub fn clean_steam_description(raw: &str, max_bytes: usize) -> String {
    let raw = truncate_utf8(raw, MAX_RAW_DESC_BYTES.max(max_bytes));
    let mut stripped = String::with_capacity(raw.len());
    let mut idx = 0usize;
    while idx < raw.len() {
        let ch = raw[idx..].chars().next().unwrap();
        if ch == '\r' {
            idx += 1;
            continue;
        }
        if ch == '['
            && let Some(close_rel) = truncate_utf8(&raw[idx + 1..], MAX_BBCODE_TAG_BYTES + 1).find(']')
            && close_rel > 0
            && close_rel <= MAX_BBCODE_TAG_BYTES
        {
            let inner = &raw[idx + 1..idx + 1 + close_rel];
            if let Some((is_bullet, is_block_close)) = is_steam_bbcode_tag(inner) {
                if is_bullet {
                    if !stripped.ends_with('\n') && !stripped.is_empty() {
                        stripped.push('\n');
                    }
                    stripped.push_str("- ");
                } else if is_block_close && !stripped.ends_with('\n') && !stripped.is_empty() {
                    stripped.push('\n');
                }
                idx += 1 + close_rel + 1;
                continue;
            }
        }
        stripped.push(ch);
        idx += ch.len_utf8();
    }

    let mut collapsed = String::with_capacity(stripped.len());
    let mut newlines = 0usize;
    for raw_line in stripped.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            if !collapsed.is_empty() && newlines < 1 {
                collapsed.push('\n');
                newlines += 1;
            }
            continue;
        }
        if !collapsed.is_empty() {
            collapsed.push('\n');
        }
        collapsed.push_str(trimmed);
        newlines = 0;
    }

    let result = collapsed.trim().to_string();
    if max_bytes == 0 {
        return String::new();
    }
    if result.len() <= max_bytes {
        return result;
    }
    let reserve = if max_bytes >= 3 { 3 } else { 0 };
    let mut cut = max_bytes - reserve;
    while cut > 0 && !result.is_char_boundary(cut) {
        cut -= 1;
    }
    let mut out = result[..cut].trim_end().to_string();
    if reserve == 3 {
        out.push_str("...");
    }
    out
}

const MAX_JSON_DEPTH: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
enum JsonVal {
    Null,
    Bool(bool),
    NumU64(Option<u64>),
    Str(String),
    Arr(Vec<JsonVal>),
    Obj(Vec<(String, JsonVal)>),
}

struct JsonReader<'a> {
    s: &'a [u8],
    pos: usize,
}

impl<'a> JsonReader<'a> {
    fn new(s: &'a [u8]) -> Self {
        let pos = if s.starts_with(b"\xEF\xBB\xBF") { 3 } else { 0 };
        Self { s, pos }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.s.len() && matches!(self.s[self.pos], b' ' | b'\t' | b'\r' | b'\n') {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.s.get(self.pos).copied()
    }

    fn parse_val(&mut self, depth: usize) -> Option<JsonVal> {
        if depth >= MAX_JSON_DEPTH {
            return None;
        }
        match self.peek()? {
            b'{' => self.parse_obj(depth + 1),
            b'[' => self.parse_arr(depth + 1),
            b'"' => Some(JsonVal::Str(self.parse_str()?)),
            b't' => self.consume_kw(b"true", JsonVal::Bool(true)),
            b'f' => self.consume_kw(b"false", JsonVal::Bool(false)),
            b'n' => self.consume_kw(b"null", JsonVal::Null),
            b'-' | b'0'..=b'9' => Some(JsonVal::NumU64(self.parse_num())),
            _ => None,
        }
    }

    fn consume_kw(&mut self, kw: &[u8], val: JsonVal) -> Option<JsonVal> {
        if self.s[self.pos..].starts_with(kw) {
            self.pos += kw.len();
            Some(val)
        } else {
            None
        }
    }

    fn parse_num(&mut self) -> Option<u64> {
        let start = self.pos;
        if self.pos < self.s.len() && self.s[self.pos] == b'-' {
            self.pos += 1;
        }
        while self.pos < self.s.len()
            && matches!(self.s[self.pos], b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-')
        {
            self.pos += 1;
        }
        let slice = core::str::from_utf8(&self.s[start..self.pos]).ok()?;
        parse_u64_ascii(slice)
    }

    fn read_hex4(&mut self) -> Option<u16> {
        if self.pos + 4 > self.s.len() {
            return None;
        }
        let hex = core::str::from_utf8(&self.s[self.pos..self.pos + 4]).ok()?;
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        self.pos += 4;
        u16::from_str_radix(hex, 16).ok()
    }

    fn parse_str(&mut self) -> Option<String> {
        self.skip_ws();
        if self.s.get(self.pos).copied() != Some(b'"') {
            return None;
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.s.len() {
            let b = self.s[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Some(out);
            }
            if b == b'\\' {
                self.pos += 1;
                let esc = *self.s.get(self.pos)?;
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\x08'),
                    b'f' => out.push('\x0C'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let u1 = self.read_hex4()?;
                        if (0xD800..=0xDBFF).contains(&u1) {
                            if self.s.get(self.pos..self.pos + 2) == Some(b"\\u") {
                                self.pos += 2;
                                let u2 = self.read_hex4()?;
                                if (0xDC00..=0xDFFF).contains(&u2) {
                                    let cp = 0x10000
                                        + (((u1 as u32 - 0xD800) << 10) | (u2 as u32 - 0xDC00));
                                    out.push(char::from_u32(cp).unwrap_or('\u{FFFD}'));
                                } else {
                                    self.pos -= 6;
                                    out.push('\u{FFFD}');
                                }
                            } else {
                                out.push('\u{FFFD}');
                            }
                        } else {
                            out.push(char::from_u32(u1 as u32).unwrap_or('\u{FFFD}'));
                        }
                    }
                    _ => return None,
                }
                continue;
            }
            if b < 0x20 {
                return None;
            }
            if b < 0x80 {
                out.push(b as char);
                self.pos += 1;
            } else {
                let width = if (0xC2..=0xDF).contains(&b) {
                    2
                } else if (0xE0..=0xEF).contains(&b) {
                    3
                } else if (0xF0..=0xF4).contains(&b) {
                    4
                } else {
                    return None;
                };
                if self.pos + width > self.s.len() {
                    return None;
                }
                let s_ch = core::str::from_utf8(&self.s[self.pos..self.pos + width]).ok()?;
                let ch = s_ch.chars().next()?;
                out.push(ch);
                self.pos += width;
            }
        }
        None
    }

    fn parse_arr(&mut self, depth: usize) -> Option<JsonVal> {
        self.pos += 1; // '['
        let mut items = Vec::new();
        if self.peek()? == b']' {
            self.pos += 1;
            return Some(JsonVal::Arr(items));
        }
        loop {
            items.push(self.parse_val(depth)?);
            match self.peek()? {
                b',' => self.pos += 1,
                b']' => {
                    self.pos += 1;
                    return Some(JsonVal::Arr(items));
                }
                _ => return None,
            }
        }
    }

    fn parse_obj(&mut self, depth: usize) -> Option<JsonVal> {
        self.pos += 1; // '{'
        let mut fields = Vec::new();
        if self.peek()? == b'}' {
            self.pos += 1;
            return Some(JsonVal::Obj(fields));
        }
        loop {
            let k = self.parse_str()?;
            if self.peek()? != b':' {
                return None;
            }
            self.pos += 1;
            let v = self.parse_val(depth)?;
            fields.push((k, v));
            match self.peek()? {
                b',' => self.pos += 1,
                b'}' => {
                    self.pos += 1;
                    return Some(JsonVal::Obj(fields));
                }
                _ => return None,
            }
        }
    }
}

fn json_field<'a>(obj: &'a [(String, JsonVal)], key: &str) -> Option<&'a JsonVal> {
    obj.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

fn json_as_u64(v: &JsonVal) -> Option<u64> {
    match v {
        JsonVal::NumU64(n) => *n,
        JsonVal::Str(s) => parse_u64_ascii(s),
        _ => None,
    }
}

/// Parse Steam `ISteamRemoteStorage/GetPublishedFileDetails/v1/` JSON response cleanly.
pub fn parse_steam_details_json(bytes: &[u8]) -> Vec<SteamItemMeta> {
    let mut reader = JsonReader::new(bytes);
    let Some(JsonVal::Obj(root)) = reader.parse_val(0) else {
        return Vec::new();
    };
    let Some(JsonVal::Obj(resp)) = json_field(&root, "response") else {
        return Vec::new();
    };
    let Some(JsonVal::Arr(details)) = json_field(resp, "publishedfiledetails") else {
        return Vec::new();
    };

    let mut out = Vec::with_capacity(details.len());
    for entry in details {
        let JsonVal::Obj(fields) = entry else {
            continue;
        };
        let Some(1) = json_field(fields, "result").and_then(json_as_u64) else {
            continue;
        };
        let Some(id) = json_field(fields, "publishedfileid")
            .and_then(json_as_u64)
            .filter(|&id| id > 0)
        else {
            continue;
        };
        let title = match json_field(fields, "title") {
            Some(JsonVal::Str(t)) => {
                let cleaned = t.replace(['\r', '\n'], " ");
                truncate_utf8(cleaned.trim(), 256).trim_end().to_string()
            }
            _ => continue,
        };
        if title.is_empty() {
            continue;
        }
        let description = match json_field(fields, "description") {
            Some(JsonVal::Str(d)) => clean_steam_description(d, MAX_DESC_BYTES),
            _ => String::new(),
        };
        let time_updated = json_field(fields, "time_updated")
            .and_then(json_as_u64)
            .unwrap_or(0);

        let mut tags_vec = Vec::new();
        let mut total_tags_bytes = 0usize;
        if let Some(JsonVal::Arr(tags)) = json_field(fields, "tags") {
            for t in tags {
                if tags_vec.len() >= 32 {
                    break;
                }
                if let JsonVal::Obj(tf) = t
                    && let Some(JsonVal::Str(tag)) = json_field(tf, "tag")
                {
                    let clean_tag = tag.replace(['\r', '\n'], " ");
                    let trimmed = truncate_utf8(clean_tag.trim(), 64).trim_end();
                    if trimmed.is_empty()
                        || tags_vec
                            .iter()
                            .any(|existing: &String| existing.eq_ignore_ascii_case(trimmed))
                    {
                        continue;
                    }
                    let added_bytes = trimmed.len() + if tags_vec.is_empty() { 0 } else { 2 };
                    if total_tags_bytes + added_bytes > 512 {
                        break;
                    }
                    total_tags_bytes += added_bytes;
                    tags_vec.push(trimmed.to_string());
                }
            }
        }
        let tags = tags_vec.join(", ");

        out.push(SteamItemMeta {
            id,
            title,
            description,
            tags,
            time_updated,
        });
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScannedFile {
    pub bucket: AliasBucket,
    pub rel_depth: u8,
    pub stem_lower: String,
    pub ext_lower: String,
    pub exact_disk_path: String,
    pub had_uppercase: bool,
    pub had_nested_subdir: bool,
    pub size_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScannedMod {
    pub id: u64,
    pub install_path: String,
    pub acf_present_for_root: bool,
    pub acf_installed: Option<InstalledAcfEntry>,
    pub acf_time_updated: u64,
    pub hint_title: String,
    pub local_description: String,
    pub local_tags: String,
    pub files: Vec<ScannedFile>,
    pub misplaced_root_files: u32,
}

/// User-linked external folder entry in `[links]`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LinkedFolder {
    pub slug: String,
    pub tier: ModTier,
    pub path: String,
}

impl LinkedFolder {
    pub fn uid(&self) -> String {
        match self.tier {
            ModTier::Override => format!("link_ovr:{}", self.slug),
            ModTier::Development => format!("link_dev:{}", self.slug),
        }
    }
}

/// Color count supported for separator banners (`0..SEPARATOR_COLOR_COUNT`).
pub const SEPARATOR_COLOR_COUNT: u8 = 6;

/// Magic target UID used in [`ModProfile::file_pins`] when a local root folder
/// (`override/` or `development/`) is pinned as the winner for a conflicting file.
pub const LOCAL_PIN_TARGET: &str = "local";

/// Key identifying one per-file conflict winner override in [`ModProfile::file_pins`].
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct FilePinKey {
    pub tier: ModTier,
    pub bucket: AliasBucket,
    pub filename: String,
}

/// Persisted pin whose file is currently not part of an active conflict in `tier`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnmatchedFilePin {
    pub tier: ModTier,
    pub bucket: AliasBucket,
    pub filename: String,
    pub pinned_target: String,
    pub target_active: bool,
}

/// Visual section separator stored per profile and ordered alongside mods in `override_order` / `dev_order`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeparatorSpec {
    pub tier: ModTier,
    pub title: String,
    pub color: u8,
    pub collapsed: bool,
}

/// Named load-order and toggle profile persisted inside `cx-mods.cfg`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModProfile {
    pub name: String,
    pub override_order: Vec<String>,
    pub override_disabled: BTreeSet<String>,
    pub dev_order: Vec<String>,
    pub dev_disabled: BTreeSet<String>,
    pub dev_master_off: bool,
    pub separators: BTreeMap<String, SeparatorSpec>,
    pub file_pins: BTreeMap<FilePinKey, String>,
}

impl Default for ModProfile {
    fn default() -> Self {
        Self {
            name: String::from("default"),
            override_order: Vec::new(),
            override_disabled: BTreeSet::new(),
            dev_order: Vec::new(),
            dev_disabled: BTreeSet::new(),
            dev_master_off: false,
            separators: BTreeMap::new(),
            file_pins: BTreeMap::new(),
        }
    }
}

impl ModProfile {
    pub fn order(&self, tier: ModTier) -> &[String] {
        match tier {
            ModTier::Override => &self.override_order,
            ModTier::Development => &self.dev_order,
        }
    }

    pub fn order_mut(&mut self, tier: ModTier) -> &mut Vec<String> {
        match tier {
            ModTier::Override => &mut self.override_order,
            ModTier::Development => &mut self.dev_order,
        }
    }

    pub fn disabled(&self, tier: ModTier) -> &BTreeSet<String> {
        match tier {
            ModTier::Override => &self.override_disabled,
            ModTier::Development => &self.dev_disabled,
        }
    }

    pub fn disabled_mut(&mut self, tier: ModTier) -> &mut BTreeSet<String> {
        match tier {
            ModTier::Override => &mut self.override_disabled,
            ModTier::Development => &mut self.dev_disabled,
        }
    }
}

/// Unified persisted config (`cx-mods.cfg`) holding named profiles, linked folders, titles, and Steam metadata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModManagerConfig {
    pub active_profile: String,
    pub profiles: BTreeMap<String, ModProfile>,
    pub links: Vec<LinkedFolder>,
    pub titles: BTreeMap<String, String>,
    pub steam_titles: BTreeMap<u64, String>,
    pub steam_descs: BTreeMap<u64, String>,
    pub steam_tags: BTreeMap<u64, String>,
}

impl Default for ModManagerConfig {
    fn default() -> Self {
        let mut profiles = BTreeMap::new();
        profiles.insert(String::from("default"), ModProfile::default());
        Self {
            active_profile: String::from("default"),
            profiles,
            links: Vec::new(),
            titles: BTreeMap::new(),
            steam_titles: BTreeMap::new(),
            steam_descs: BTreeMap::new(),
            steam_tags: BTreeMap::new(),
        }
    }
}

pub fn normalize_profile_name(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.trim().chars() {
        if ch.is_control() || matches!(ch, '[' | ']' | '=' | ';' | '\r' | '\n' | '\t' | ',') {
            out.push('_');
        } else {
            out.push(ch);
        }
    }
    let trimmed = out.trim();
    if trimmed.is_empty() {
        String::from("default")
    } else {
        trimmed.to_string()
    }
}

impl ModManagerConfig {
    pub fn ensure_active_profile(&mut self) -> &mut ModProfile {
        let key = normalize_profile_name(&self.active_profile);
        self.active_profile = key.clone();
        self.profiles.entry(key.clone()).or_insert_with(|| ModProfile {
            name: key,
            ..Default::default()
        })
    }

    pub fn active_profile_ref(&self) -> Option<&ModProfile> {
        self.profiles
            .get(&self.active_profile)
            .or_else(|| self.profiles.get("default"))
            .or_else(|| self.profiles.values().next())
    }
}

fn push_unique_str(vec: &mut Vec<String>, val: String) {
    if !val.is_empty() && !vec.contains(&val) {
        vec.push(val);
    }
}

fn parse_link_uid(raw_key: &str) -> Option<(ModTier, String)> {
    let k = raw_key.trim();
    if let Some(slug) = k.strip_prefix("link_ovr:") {
        return Some((ModTier::Override, slugify_folder_name(slug)));
    }
    if let Some(slug) = k.strip_prefix("link_dev:") {
        return Some((ModTier::Development, slugify_folder_name(slug)));
    }
    None
}

/// Migrate a legacy single-profile `WorkshopUserConfig` (`cx-workshop.cfg`) to `ModManagerConfig`.
pub fn migrate_legacy_workshop_cfg(old: &WorkshopUserConfig) -> ModManagerConfig {
    let mut cfg = ModManagerConfig::default();
    let prof = cfg.ensure_active_profile();
    for &id in &old.order {
        push_unique_str(&mut prof.override_order, format!("ws:{id}"));
    }
    for &id in &old.disabled {
        prof.override_disabled.insert(format!("ws:{id}"));
    }
    for (id, title) in &old.titles {
        cfg.titles.insert(format!("ws:{id}"), title.clone());
    }
    cfg.steam_titles = old.steam_titles.clone();
    cfg.steam_descs = old.steam_descs.clone();
    cfg.steam_tags = old.steam_tags.clone();
    cfg
}

fn normalize_file_pin_target(raw: &str) -> String {
    let t = raw.trim();
    if t.eq_ignore_ascii_case(LOCAL_PIN_TARGET) {
        String::from(LOCAL_PIN_TARGET)
    } else {
        t.to_string()
    }
}

fn parse_tier_digit(s: &str) -> Option<ModTier> {
    match s.trim() {
        "0" => Some(ModTier::Override),
        "1" => Some(ModTier::Development),
        _ => None,
    }
}

fn is_valid_uid_token(uid: &str) -> bool {
    !uid.is_empty() && !uid.chars().any(|c| c.is_control() || matches!(c, ',' | ';' | '=' | '|'))
}

fn parse_file_pin_raw(raw: &str) -> Option<(FilePinKey, String)> {
    let mut it = raw.splitn(4, '|');
    let tier_r = it.next()?.trim();
    let bucket_r = it.next()?.trim();
    let file_r = it.next()?.trim();
    let target_r = it.next()?.trim();
    let tier = parse_tier_digit(tier_r)?;
    let bucket = AliasBucket::from_alias(bucket_r)?;
    let filename = file_r.to_ascii_lowercase();
    if filename.is_empty()
        || filename.contains('|')
        || filename.chars().any(|c| c.is_control())
        || target_r.is_empty()
        || target_r.chars().any(|c| c.is_control())
    {
        return None;
    }
    Some((
        FilePinKey {
            tier,
            bucket,
            filename,
        },
        normalize_file_pin_target(target_r),
    ))
}

fn format_file_pin_raw(key: &FilePinKey, target: &str) -> String {
    format!(
        "{}|{}|{}|{}",
        key.tier as u8,
        key.bucket.as_label(),
        key.filename,
        target
    )
}

fn parse_cfg_link_path(raw: &str) -> Option<(String, bool)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let b = trimmed.as_bytes();
    let looks_win = (b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':')
        || trimmed.starts_with("\\\\")
        || trimmed.starts_with("\\\\?\\")
        || trimmed.starts_with("//?/");
    let norm = normalize_path(trimmed, looks_win);
    if norm.is_empty() {
        return None;
    }
    let is_abs = if looks_win {
        let nb = norm.as_bytes();
        (nb.len() >= 3 && nb[0].is_ascii_alphabetic() && nb[1] == b':' && nb[2] == b'\\')
            || (norm.starts_with("\\\\") && parent_dir(&norm, true).is_some())
    } else {
        norm.starts_with('/')
    };
    if !is_abs || parent_dir(&norm, looks_win).is_none() {
        return None;
    }
    Some((norm, looks_win))
}

fn link_path_looks_win(path: &str) -> bool {
    let b = path.as_bytes();
    (b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':') || path.starts_with("\\\\")
}

/// Parse `cx-mods.cfg` into [`ModManagerConfig`].
pub fn parse_mods_cfg(bytes: &[u8]) -> ModManagerConfig {
    #[derive(Clone, Debug, PartialEq, Eq)]
    enum Sec {
        Global,
        Unknown,
        Profile(String),
        Links,
        Titles,
        SteamTitles,
        SteamDescs,
        SteamTags,
    }

    let text = String::from_utf8_lossy(bytes);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let mut cfg = ModManagerConfig::default();
    let mut sec = Sec::Global;

    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            let name = &line[1..line.len() - 1];
            if let Some(prefix) = name.get(..8)
                && prefix.eq_ignore_ascii_case("profile.")
            {
                let p = &name[8..];
                let pnorm = normalize_profile_name(p);
                cfg.profiles.entry(pnorm.clone()).or_insert_with(|| ModProfile {
                    name: pnorm.clone(),
                    ..Default::default()
                });
                sec = Sec::Profile(pnorm);
            } else if name.eq_ignore_ascii_case("links") {
                sec = Sec::Links;
            } else if name.eq_ignore_ascii_case("titles") {
                sec = Sec::Titles;
            } else if name.eq_ignore_ascii_case("steam_titles") {
                sec = Sec::SteamTitles;
            } else if name.eq_ignore_ascii_case("steam_descs") {
                sec = Sec::SteamDescs;
            } else if name.eq_ignore_ascii_case("steam_tags") {
                sec = Sec::SteamTags;
            } else {
                sec = Sec::Unknown;
            }
            continue;
        }

        let Some((k_raw, v_raw)) = line.split_once('=') else {
            continue;
        };
        let k_unesc = if matches!(sec, Sec::Titles) {
            unescape_cfg_value(k_raw.trim())
        } else {
            k_raw.trim().to_string()
        };
        let k = k_unesc.trim();
        let v = unescape_cfg_value(v_raw.trim());
        let vt = v.trim();
        match &sec {
            Sec::Global => {
                if k == "active_profile" && !vt.is_empty() {
                    cfg.active_profile = normalize_profile_name(vt);
                }
            }
            Sec::Unknown => {}
            Sec::Profile(pname) => {
                let prof = cfg.profiles.entry(pname.clone()).or_insert_with(|| ModProfile {
                    name: pname.clone(),
                    ..Default::default()
                });
                match k {
                    "override_order" | "order" => {
                        for item in vt.split(',') {
                            let t = item.trim();
                            if !t.is_empty() {
                                push_unique_str(&mut prof.override_order, t.to_string());
                            }
                        }
                    }
                    "override_disabled" | "disabled" => {
                        for item in vt.split(',') {
                            let t = item.trim();
                            if !t.is_empty() {
                                prof.override_disabled.insert(t.to_string());
                            }
                        }
                    }
                    "dev_order" => {
                        for item in vt.split(',') {
                            let t = item.trim();
                            if !t.is_empty() {
                                push_unique_str(&mut prof.dev_order, t.to_string());
                            }
                        }
                    }
                    "dev_disabled" => {
                        for item in vt.split(',') {
                            let t = item.trim();
                            if !t.is_empty() {
                                prof.dev_disabled.insert(t.to_string());
                            }
                        }
                    }
                    "dev_master_off" => {
                        prof.dev_master_off = vt == "1" || vt.eq_ignore_ascii_case("true");
                    }
                    "separator" => {
                        let mut it = vt.splitn(5, '|');
                        if let (Some(uid_r), Some(tier_r), Some(col_r), Some(coll_r), Some(title_r)) =
                            (it.next(), it.next(), it.next(), it.next(), it.next())
                        {
                            let uid = uid_r.trim();
                            if is_separator_uid(uid)
                                && uid.len() > 8
                                && is_valid_uid_token(uid)
                                && let Some(tier) = parse_tier_digit(tier_r)
                                && ((tier == ModTier::Override && uid.starts_with("sep_ovr:"))
                                    || (tier == ModTier::Development && uid.starts_with("sep_dev:")))
                            {
                                let color = (parse_u64_ascii(col_r.trim()).unwrap_or(0)
                                    % SEPARATOR_COLOR_COUNT as u64) as u8;
                                let collapsed = coll_r.trim() == "1";
                                let clean_t = title_r.trim();
                                let title = if clean_t.is_empty() {
                                    String::from("Section")
                                } else {
                                    clean_t.to_string()
                                };
                                prof.separators.insert(
                                    uid.to_string(),
                                    SeparatorSpec {
                                        tier,
                                        title,
                                        color,
                                        collapsed,
                                    },
                                );
                            }
                        }
                    }
                    "file_pin" => {
                        if let Some((pin_key, target)) = parse_file_pin_raw(vt) {
                            prof.file_pins.insert(pin_key, target);
                        }
                    }
                    _ => {}
                }
            }
            Sec::Links => {
                if let Some((tier, slug)) = parse_link_uid(k)
                    && let Some((norm_path, looks_win)) = parse_cfg_link_path(vt)
                    && !cfg.links.iter().any(|l| l.tier == tier && l.slug == slug)
                {
                    let dk = dedup_key(&norm_path, looks_win);
                    if !cfg
                        .links
                        .iter()
                        .any(|l| l.tier == tier && dedup_key(&l.path, link_path_looks_win(&l.path)) == dk)
                    {
                        cfg.links.push(LinkedFolder {
                            slug,
                            tier,
                            path: norm_path,
                        });
                    }
                }
            }
            Sec::Titles => {
                if !k.is_empty() && !vt.is_empty() {
                    let uid_key = if parse_u64_ascii(k).is_some() {
                        format!("ws:{k}")
                    } else {
                        k.to_string()
                    };
                    cfg.titles.insert(uid_key, vt.to_string());
                }
            }
            Sec::SteamTitles => {
                if let Some(id) = parse_u64_ascii(k) && !vt.is_empty() {
                    cfg.steam_titles.insert(id, vt.to_string());
                }
            }
            Sec::SteamDescs => {
                if let Some(id) = parse_u64_ascii(k) && !vt.is_empty() {
                    cfg.steam_descs.insert(id, vt.to_string());
                }
            }
            Sec::SteamTags => {
                if let Some(id) = parse_u64_ascii(k) && !vt.is_empty() {
                    cfg.steam_tags.insert(id, vt.to_string());
                }
            }
        }
    }

    let _ = cfg.ensure_active_profile();
    cfg
}

/// Serialize `cx-mods.cfg` deterministically.
pub fn format_mods_cfg(cfg: &ModManagerConfig) -> Vec<u8> {
    let mut out = String::from(
        "# CX Mod & Asset Manager configuration (profiles, linked folders, load order, Steam metadata).\n\
         # Under override_order / dev_order, packages listed first have highest priority when files overlap.\n\n",
    );
    out.push_str(&format!(
        "active_profile = {}\n",
        escape_cfg_value(&cfg.active_profile)
    ));

    for (name, p) in &cfg.profiles {
        out.push_str(&format!("\n[profile.{}]\n", normalize_profile_name(name)));
        out.push_str(&format!(
            "dev_master_off = {}\n",
            if p.dev_master_off { 1 } else { 0 }
        ));
        for uid in &p.override_order {
            out.push_str(&format!("override_order = {}\n", escape_cfg_value(uid)));
        }
        for uid in &p.override_disabled {
            out.push_str(&format!("override_disabled = {}\n", escape_cfg_value(uid)));
        }
        for uid in &p.dev_order {
            out.push_str(&format!("dev_order = {}\n", escape_cfg_value(uid)));
        }
        for uid in &p.dev_disabled {
            out.push_str(&format!("dev_disabled = {}\n", escape_cfg_value(uid)));
        }
        for (uid, sep) in &p.separators {
            let clean = sep.title.replace(['\r', '\n'], " ");
            let clean = clean.trim();
            let raw = format!(
                "{uid}|{}|{}|{}|{}",
                sep.tier as u8,
                sep.color % SEPARATOR_COLOR_COUNT,
                u8::from(sep.collapsed),
                if clean.is_empty() { "Section" } else { clean }
            );
            out.push_str(&format!("separator = {}\n", escape_cfg_value(&raw)));
        }
        for (pin_key, target) in &p.file_pins {
            let raw = format_file_pin_raw(pin_key, target);
            out.push_str(&format!("file_pin = {}\n", escape_cfg_value(&raw)));
        }
    }

    if !cfg.links.is_empty() {
        out.push_str("\n[links]\n");
        for l in &cfg.links {
            if !l.path.trim().is_empty() {
                out.push_str(&format!(
                    "{} = {}\n",
                    l.uid(),
                    escape_cfg_value(l.path.trim())
                ));
            }
        }
    }

    if !cfg.titles.is_empty() {
        out.push_str("\n[titles]\n");
        for (uid, t) in &cfg.titles {
            let clean = t.replace(['\r', '\n'], " ");
            let clean = clean.trim();
            if !clean.is_empty() {
                out.push_str(&format!(
                    "{} = {}\n",
                    escape_cfg_value(uid),
                    escape_cfg_value(clean)
                ));
            }
        }
    }

    if !cfg.steam_titles.is_empty() {
        out.push_str("\n[steam_titles]\n");
        for (id, t) in &cfg.steam_titles {
            let clean = t.replace(['\r', '\n'], " ");
            let clean = clean.trim();
            if !clean.is_empty() {
                out.push_str(&format!("{id} = {}\n", escape_cfg_value(clean)));
            }
        }
    }
    if !cfg.steam_descs.is_empty() {
        out.push_str("\n[steam_descs]\n");
        for (id, d) in &cfg.steam_descs {
            let trimmed = d.trim();
            if !trimmed.is_empty() {
                out.push_str(&format!("{id} = {}\n", escape_cfg_value(trimmed)));
            }
        }
    }
    if !cfg.steam_tags.is_empty() {
        out.push_str("\n[steam_tags]\n");
        for (id, tags) in &cfg.steam_tags {
            let clean = tags.replace(['\r', '\n'], " ");
            let clean = clean.trim();
            if !clean.is_empty() {
                out.push_str(&format!("{id} = {}\n", escape_cfg_value(clean)));
            }
        }
    }
    out.into_bytes()
}

fn pct_encode_token(s: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        let safe = b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':');
        if safe {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0F) as usize] as char);
        }
    }
    out
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn pct_decode_token(s: &str) -> Result<String, String> {
    let b = s.as_bytes();
    let mut raw = Vec::with_capacity(b.len());
    let mut i = 0usize;
    while i < b.len() {
        if b[i] == b'%' {
            if i + 2 >= b.len() {
                return Err(String::from("truncated percent-escape in profile code"));
            }
            let hi = hex_val(b[i + 1]).ok_or_else(|| String::from("bad hex in profile code"))?;
            let lo = hex_val(b[i + 2]).ok_or_else(|| String::from("bad hex in profile code"))?;
            raw.push((hi << 4) | lo);
            i += 3;
        } else {
            raw.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(raw).map_err(|_| String::from("invalid UTF-8 in profile code"))
}

/// Export the active profile as a portable `CXMODS1` clipboard code.
pub fn export_profile_code(cfg: &ModManagerConfig) -> String {
    let prof = cfg.active_profile_ref().cloned().unwrap_or_default();
    let join_enc = |items: &[String]| -> String {
        items
            .iter()
            .map(|u| pct_encode_token(u))
            .collect::<Vec<_>>()
            .join(",")
    };
    let dis_ovr: Vec<String> = prof.override_disabled.iter().cloned().collect();
    let dis_dev: Vec<String> = prof.dev_disabled.iter().cloned().collect();
    let mut out = format!(
        "CXMODS1;name={};dev_off={};ovr={};ovr_off={};dev={};dev_off_ids={}",
        pct_encode_token(&prof.name),
        if prof.dev_master_off { 1 } else { 0 },
        join_enc(&prof.override_order),
        join_enc(&dis_ovr),
        join_enc(&prof.dev_order),
        join_enc(&dis_dev),
    );
    if !prof.separators.is_empty() {
        let seps: Vec<String> = prof
            .separators
            .iter()
            .map(|(uid, sep)| {
                pct_encode_token(&format!(
                    "{uid}|{}|{}|{}|{}",
                    sep.tier as u8,
                    sep.color % SEPARATOR_COLOR_COUNT,
                    u8::from(sep.collapsed),
                    sep.title.replace(['\r', '\n'], " ").trim()
                ))
            })
            .collect();
        out.push_str(";seps=");
        out.push_str(&seps.join(","));
    }
    if !prof.file_pins.is_empty() {
        let pins: Vec<String> = prof
            .file_pins
            .iter()
            .map(|(k, target)| pct_encode_token(&format_file_pin_raw(k, target)))
            .collect();
        out.push_str(";pins=");
        out.push_str(&pins.join(","));
    }
    out
}

/// Import a `CXMODS1` profile code into `cfg`, activating and returning the imported profile name.
pub fn import_profile_code(cfg: &mut ModManagerConfig, raw: &str) -> Result<String, String> {
    let compact: String = raw
        .trim()
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let rest = compact
        .strip_prefix("CXMODS1;")
        .ok_or_else(|| String::from("clipboard does not start with 'CXMODS1;'"))?;
    let mut prof = ModProfile::default();
    let mut name_set = false;
    for part in rest.split(';') {
        if part.is_empty() {
            continue;
        }
        let (k, v) = part
            .split_once('=')
            .ok_or_else(|| format!("malformed token in CXMODS1: {part}"))?;
        match k {
            "name" => {
                let dec = pct_decode_token(v)?;
                prof.name = normalize_profile_name(&dec);
                name_set = true;
            }
            "dev_off" => {
                prof.dev_master_off = v == "1" || v.eq_ignore_ascii_case("true");
            }
            "ovr" => {
                for tok in v.split(',').filter(|s| !s.is_empty()) {
                    let dec = pct_decode_token(tok)?;
                    if !is_valid_uid_token(&dec) {
                        return Err(format!("invalid override mod token in CXMODS1: {dec}"));
                    }
                    push_unique_str(&mut prof.override_order, dec);
                }
            }
            "ovr_off" => {
                for tok in v.split(',').filter(|s| !s.is_empty()) {
                    let dec = pct_decode_token(tok)?;
                    if !is_valid_uid_token(&dec) {
                        return Err(format!("invalid override disabled token in CXMODS1: {dec}"));
                    }
                    prof.override_disabled.insert(dec);
                }
            }
            "dev" => {
                for tok in v.split(',').filter(|s| !s.is_empty()) {
                    let dec = pct_decode_token(tok)?;
                    if !is_valid_uid_token(&dec) {
                        return Err(format!("invalid dev mod token in CXMODS1: {dec}"));
                    }
                    push_unique_str(&mut prof.dev_order, dec);
                }
            }
            "dev_off_ids" => {
                for tok in v.split(',').filter(|s| !s.is_empty()) {
                    let dec = pct_decode_token(tok)?;
                    if !is_valid_uid_token(&dec) {
                        return Err(format!("invalid dev disabled token in CXMODS1: {dec}"));
                    }
                    prof.dev_disabled.insert(dec);
                }
            }
            "seps" => {
                for tok in v.split(',').filter(|s| !s.is_empty()) {
                    let dec = pct_decode_token(tok)?;
                    let mut it = dec.splitn(5, '|');
                    let (Some(uid_r), Some(tier_r), Some(col_r), Some(coll_r), Some(title_r)) =
                        (it.next(), it.next(), it.next(), it.next(), it.next())
                    else {
                        return Err(String::from("malformed separator entry in CXMODS1"));
                    };
                    let uid = uid_r.trim();
                    let Some(tier) = parse_tier_digit(tier_r) else {
                        return Err(String::from("invalid separator tier in CXMODS1"));
                    };
                    if !is_separator_uid(uid)
                        || !is_valid_uid_token(uid)
                        || !((tier == ModTier::Override && uid.starts_with("sep_ovr:"))
                            || (tier == ModTier::Development && uid.starts_with("sep_dev:")))
                    {
                        return Err(String::from("invalid separator uid in CXMODS1"));
                    }
                    let color = (parse_u64_ascii(col_r.trim()).unwrap_or(0)
                        % SEPARATOR_COLOR_COUNT as u64) as u8;
                    let collapsed = coll_r.trim() == "1";
                    let clean_t: String = title_r
                        .chars()
                        .map(|c| if c == '\r' || c == '\n' { ' ' } else { c })
                        .collect();
                    let title = clean_t.trim();
                    prof.separators.insert(
                        uid.to_string(),
                        SeparatorSpec {
                            tier,
                            title: if title.is_empty() {
                                String::from("Section")
                            } else {
                                title.to_string()
                            },
                            color,
                            collapsed,
                        },
                    );
                }
            }
            "pins" => {
                for tok in v.split(',').filter(|s| !s.is_empty()) {
                    let dec = pct_decode_token(tok)?;
                    let Some((pin_key, target)) = parse_file_pin_raw(&dec) else {
                        return Err(String::from("malformed file pin entry in CXMODS1"));
                    };
                    prof.file_pins.insert(pin_key, target);
                }
            }
            _ => {}
        }
    }
    if !name_set || prof.name.is_empty() {
        prof.name = String::from("imported");
    }
    let base_name = prof.name.clone();
    let mut final_name = base_name.clone();
    let mut n = 2u32;
    while cfg.profiles.contains_key(&final_name) {
        final_name = format!("{base_name}_{n}");
        n += 1;
    }
    prof.name = final_name.clone();
    cfg.profiles.insert(final_name.clone(), prof);
    cfg.active_profile = final_name.clone();
    Ok(final_name)
}

fn sync_uid_order_with_visible(order: &mut Vec<String>, visible_order: &[String]) {
    let mut merged = Vec::with_capacity(visible_order.len() + order.len());
    let mut seen = BTreeSet::new();
    for uid in visible_order {
        if seen.insert(uid.clone()) {
            merged.push(uid.clone());
        }
    }
    for uid in order.iter() {
        if seen.insert(uid.clone()) {
            merged.push(uid.clone());
        }
    }
    *order = merged;
}

pub fn toggle_mod_uid(cfg: &mut ModManagerConfig, tier: ModTier, uid: &str, enabled: bool) -> bool {
    if is_separator_uid(uid) {
        return false;
    }
    let prof = cfg.ensure_active_profile();
    let dis = prof.disabled_mut(tier);
    if enabled {
        dis.remove(uid)
    } else {
        dis.insert(uid.to_string())
    }
}

pub fn move_mod_uid_to(
    cfg: &mut ModManagerConfig,
    tier: ModTier,
    uid: &str,
    new_visible_idx: usize,
    visible_order: &[String],
) -> bool {
    let Some(cur_vis) = visible_order.iter().position(|u| u == uid) else {
        return false;
    };
    let mut reordered = visible_order.to_vec();
    let clamped = new_visible_idx.min(reordered.len().saturating_sub(1));
    if clamped == cur_vis {
        return false;
    }
    let item = reordered.remove(cur_vis);
    reordered.insert(clamped, item);
    let prof = cfg.ensure_active_profile();
    sync_uid_order_with_visible(prof.order_mut(tier), &reordered);
    true
}

pub fn move_mod_uid(
    cfg: &mut ModManagerConfig,
    tier: ModTier,
    uid: &str,
    delta: i32,
    visible_order: &[String],
) -> bool {
    let Some(cur) = visible_order.iter().position(|u| u == uid) else {
        return false;
    };
    let max_idx = visible_order.len().saturating_sub(1).min(i64::MAX as usize) as i64;
    let target = (cur as i64)
        .saturating_add(delta as i64)
        .clamp(0, max_idx) as usize;
    move_mod_uid_to(cfg, tier, uid, target, visible_order)
}

pub fn activate_mod_uid_at(
    cfg: &mut ModManagerConfig,
    tier: ModTier,
    uid: &str,
    target_active_idx: usize,
    active_order: &[String],
) -> bool {
    let prof = cfg.ensure_active_profile();
    let was_disabled = prof.disabled_mut(tier).remove(uid);
    let prev_order = prof.order(tier).to_vec();
    let mut next_active = Vec::with_capacity(active_order.len() + 1);
    for u in active_order {
        if u != uid {
            next_active.push(u.clone());
        }
    }
    let insert_at = target_active_idx.min(next_active.len());
    next_active.insert(insert_at, uid.to_string());
    sync_uid_order_with_visible(prof.order_mut(tier), &next_active);
    was_disabled || prof.order(tier) != prev_order.as_slice()
}

pub fn set_tier_all_enabled(
    cfg: &mut ModManagerConfig,
    tier: ModTier,
    eligible_uids: &[String],
    enabled: bool,
) -> bool {
    let prof = cfg.ensure_active_profile();
    let dis = prof.disabled_mut(tier);
    let mut changed = false;
    for uid in eligible_uids {
        if is_separator_uid(uid) {
            continue;
        }
        if enabled {
            if dis.remove(uid) {
                changed = true;
            }
        } else if dis.insert(uid.clone()) {
            changed = true;
        }
    }
    changed
}

pub fn reset_tier_order(cfg: &mut ModManagerConfig, tier: ModTier) -> bool {
    let prof = cfg.ensure_active_profile();
    let order = prof.order_mut(tier);
    if !order.iter().any(|u| !is_separator_uid(u)) {
        return false;
    }
    order.retain(|u| is_separator_uid(u));
    true
}

pub fn set_title_uid(cfg: &mut ModManagerConfig, uid: &str, title: &str) -> bool {
    if is_separator_uid(uid) {
        return rename_separator(cfg, uid, title);
    }
    let clean: String = title
        .chars()
        .map(|c| if c == '\r' || c == '\n' { ' ' } else { c })
        .collect();
    let clean = clean.trim();
    if clean.is_empty() {
        return cfg.titles.remove(uid).is_some();
    }
    if cfg.titles.get(uid).map(|s| s.as_str()) == Some(clean) {
        return false;
    }
    cfg.titles.insert(uid.to_string(), clean.to_string());
    true
}

/// Add a section separator to the active profile at `insert_at` inside `active_order` and return its UID.
pub fn add_separator(
    cfg: &mut ModManagerConfig,
    tier: ModTier,
    title: &str,
    color: u8,
    active_order: &[String],
    insert_at: Option<usize>,
) -> String {
    let clean: String = title
        .chars()
        .map(|c| if c == '\r' || c == '\n' { ' ' } else { c })
        .collect();
    let clean_trim = clean.trim();
    let final_title = if clean_trim.is_empty() {
        String::from("Section")
    } else {
        clean_trim.to_string()
    };
    let prefix = match tier {
        ModTier::Override => "sep_ovr:",
        ModTier::Development => "sep_dev:",
    };
    let raw_slug = slugify_folder_name(&final_title);
    let mut base_slug = if raw_slug == "mod" && !final_title.eq_ignore_ascii_case("mod") {
        String::from("section")
    } else {
        raw_slug
    };
    let capped = truncate_utf8(&base_slug, 96);
    if capped.len() != base_slug.len() {
        base_slug = if capped.is_empty() {
            String::from("section")
        } else {
            capped.to_string()
        };
    }
    let prof = cfg.ensure_active_profile();
    let mut uid = format!("{prefix}{base_slug}");
    let mut n = 2u32;
    while prof.separators.contains_key(&uid) {
        uid = format!("{prefix}{base_slug}_{n}");
        n += 1;
    }
    prof.separators.insert(
        uid.clone(),
        SeparatorSpec {
            tier,
            title: final_title,
            color: color % SEPARATOR_COLOR_COUNT,
            collapsed: false,
        },
    );
    let slot = insert_at.unwrap_or(0).min(active_order.len());
    let _ = activate_mod_uid_at(cfg, tier, &uid, slot, active_order);
    uid
}

pub fn remove_separator(cfg: &mut ModManagerConfig, tier: ModTier, uid: &str) -> bool {
    if !is_separator_uid(uid) {
        return false;
    }
    let prof = cfg.ensure_active_profile();
    if !prof.separators.get(uid).is_some_and(|s| s.tier == tier) {
        return false;
    }
    let removed = prof.separators.remove(uid).is_some();
    let order = prof.order_mut(tier);
    let before = order.len();
    order.retain(|u| u != uid);
    removed || order.len() != before
}

pub fn rename_separator(cfg: &mut ModManagerConfig, uid: &str, title: &str) -> bool {
    if !is_separator_uid(uid) {
        return false;
    }
    let clean: String = title
        .chars()
        .map(|c| if c == '\r' || c == '\n' { ' ' } else { c })
        .collect();
    let clean = clean.trim();
    if clean.is_empty() {
        return false;
    }
    let prof = cfg.ensure_active_profile();
    let Some(sep) = prof.separators.get_mut(uid) else {
        return false;
    };
    if sep.title == clean {
        return false;
    }
    sep.title = clean.to_string();
    true
}

pub fn set_separator_collapsed(cfg: &mut ModManagerConfig, uid: &str, collapsed: bool) -> bool {
    if !is_separator_uid(uid) {
        return false;
    }
    let prof = cfg.ensure_active_profile();
    let Some(sep) = prof.separators.get_mut(uid) else {
        return false;
    };
    if sep.collapsed == collapsed {
        return false;
    }
    sep.collapsed = collapsed;
    true
}

pub fn set_separator_color(cfg: &mut ModManagerConfig, uid: &str, color: u8) -> bool {
    if !is_separator_uid(uid) {
        return false;
    }
    let norm = color % SEPARATOR_COLOR_COUNT;
    let prof = cfg.ensure_active_profile();
    let Some(sep) = prof.separators.get_mut(uid) else {
        return false;
    };
    if sep.color == norm {
        return false;
    }
    sep.color = norm;
    true
}

pub fn set_dev_master_off(cfg: &mut ModManagerConfig, off: bool) -> bool {
    let prof = cfg.ensure_active_profile();
    if prof.dev_master_off == off {
        return false;
    }
    prof.dev_master_off = off;
    true
}

/// Pin a winning package UID (or [`LOCAL_PIN_TARGET`]) for `(tier, bucket, filename)` in the active profile.
/// An empty `target_uid` clears the pin cleanly.
pub fn set_file_pin(
    cfg: &mut ModManagerConfig,
    tier: ModTier,
    bucket: AliasBucket,
    filename: &str,
    target_uid: &str,
) -> bool {
    let clean_file = filename.trim().to_ascii_lowercase();
    if clean_file.is_empty() || clean_file.contains('|') || clean_file.chars().any(|c| c.is_control()) {
        return false;
    }
    let clean_target = normalize_file_pin_target(target_uid);
    if clean_target.is_empty() {
        return clear_file_pin(cfg, tier, bucket, &clean_file);
    }
    if clean_target.chars().any(|c| c.is_control()) {
        return false;
    }
    let key = FilePinKey {
        tier,
        bucket,
        filename: clean_file,
    };
    let prof = cfg.ensure_active_profile();
    if prof.file_pins.get(&key).map(String::as_str) == Some(clean_target.as_str()) {
        return false;
    }
    prof.file_pins.insert(key, clean_target);
    true
}

/// Clear a per-file conflict winner pin for `(tier, bucket, filename)` in the active profile.
pub fn clear_file_pin(
    cfg: &mut ModManagerConfig,
    tier: ModTier,
    bucket: AliasBucket,
    filename: &str,
) -> bool {
    let clean_file = filename.trim().to_ascii_lowercase();
    if clean_file.is_empty() {
        return false;
    }
    let key = FilePinKey {
        tier,
        bucket,
        filename: clean_file,
    };
    cfg.ensure_active_profile().file_pins.remove(&key).is_some()
}

/// Clear all per-file pins in the active profile; returns `(changed, had_override_pins, had_dev_pins)`.
pub fn clear_all_file_pins(cfg: &mut ModManagerConfig) -> (bool, bool, bool) {
    let prof = cfg.ensure_active_profile();
    if prof.file_pins.is_empty() {
        return (false, false, false);
    }
    let had_ovr = prof.file_pins.keys().any(|k| k.tier == ModTier::Override);
    let had_dev = prof.file_pins.keys().any(|k| k.tier == ModTier::Development);
    prof.file_pins.clear();
    (true, had_ovr, had_dev)
}

pub fn select_profile(cfg: &mut ModManagerConfig, name: &str) -> bool {
    let norm = normalize_profile_name(name);
    if !cfg.profiles.contains_key(&norm) || cfg.active_profile == norm {
        return false;
    }
    cfg.active_profile = norm;
    true
}

pub fn create_profile(cfg: &mut ModManagerConfig, name: &str, clone_active: bool) -> Result<String, String> {
    let norm = normalize_profile_name(name);
    if cfg.profiles.contains_key(&norm) {
        return Err(format!("profile '{norm}' already exists"));
    }
    let mut prof = if clone_active {
        cfg.active_profile_ref().cloned().unwrap_or_default()
    } else {
        ModProfile::default()
    };
    prof.name = norm.clone();
    cfg.profiles.insert(norm.clone(), prof);
    cfg.active_profile = norm.clone();
    Ok(norm)
}

pub fn delete_profile(cfg: &mut ModManagerConfig, name: &str) -> bool {
    let norm = normalize_profile_name(name);
    if norm == "default" || cfg.profiles.len() <= 1 || cfg.profiles.remove(&norm).is_none() {
        return false;
    }
    if cfg.active_profile == norm {
        cfg.active_profile = if cfg.profiles.contains_key("default") {
            String::from("default")
        } else {
            cfg.profiles
                .keys()
                .next()
                .cloned()
                .unwrap_or_else(|| String::from("default"))
        };
        let _ = cfg.ensure_active_profile();
    }
    true
}

pub fn add_linked_folder(
    cfg: &mut ModManagerConfig,
    tier: ModTier,
    raw_path: &str,
    is_windows: bool,
) -> Result<String, String> {
    let norm_path = normalize_path(raw_path, is_windows);
    if norm_path.is_empty() {
        return Err(String::from("linked folder path is empty"));
    }
    let is_abs = if is_windows {
        let nb = norm_path.as_bytes();
        (nb.len() >= 3 && nb[0].is_ascii_alphabetic() && nb[1] == b':' && nb[2] == b'\\')
            || (norm_path.starts_with("\\\\") && parent_dir(&norm_path, true).is_some())
    } else {
        norm_path.starts_with('/')
    };
    if !is_abs {
        return Err(String::from("linked folder path must be absolute"));
    }
    if parent_dir(&norm_path, is_windows).is_none() {
        return Err(String::from("cannot link a filesystem or UNC root directory"));
    }
    let dk = dedup_key(&norm_path, is_windows);
    if let Some(existing) = cfg
        .links
        .iter()
        .find(|l| l.tier == tier && dedup_key(&l.path, is_windows) == dk)
    {
        return Ok(existing.uid());
    }
    let base_slug = slugify_folder_name(base_name(&norm_path));
    let mut slug = base_slug.clone();
    let mut n = 2u32;
    while cfg.links.iter().any(|l| l.tier == tier && l.slug == slug) {
        slug = format!("{base_slug}_{n}");
        n += 1;
    }
    let lf = LinkedFolder {
        slug,
        tier,
        path: norm_path,
    };
    let uid = lf.uid();
    cfg.links.push(lf);
    Ok(uid)
}

pub fn remove_linked_folder(cfg: &mut ModManagerConfig, uid_or_slug: &str) -> bool {
    let before = cfg.links.len();
    if uid_or_slug.contains(':') {
        cfg.links.retain(|l| l.uid() != uid_or_slug);
    } else {
        let matches = cfg.links.iter().filter(|l| l.slug == uid_or_slug).count();
        if matches == 1 {
            cfg.links.retain(|l| l.slug != uid_or_slug);
        }
    }
    cfg.links.len() != before
}

pub fn auto_sort_tier(
    cfg: &mut ModManagerConfig,
    tier: ModTier,
    active_nodes: &[crate::services::mod_manifest::DepNode],
) -> (bool, Vec<String>) {
    if active_nodes.len() < 2 {
        return (false, Vec::new());
    }
    let (sorted_uids, notes) = crate::services::mod_manifest::auto_sort_order(active_nodes);
    let active_set: BTreeSet<&str> = sorted_uids.iter().map(String::as_str).collect();
    let prof = cfg.ensure_active_profile();
    let prev = prof.order(tier).to_vec();
    let is_tier_sep = |u: &str| {
        is_separator_uid(u) && prof.separators.get(u).is_some_and(|s| s.tier == tier)
    };
    let filtered_prev: Vec<&String> = prev
        .iter()
        .filter(|u| active_set.contains(u.as_str()) || is_tier_sep(u.as_str()))
        .collect();
    let sep_slots: Vec<(usize, String)> = filtered_prev
        .iter()
        .enumerate()
        .filter(|(_, u)| is_tier_sep(u.as_str()))
        .map(|(i, u)| (i, (*u).clone()))
        .collect();
    let merged = if sep_slots.is_empty() {
        sorted_uids
    } else {
        let mut out = Vec::with_capacity(sorted_uids.len() + sep_slots.len());
        let mut mod_it = sorted_uids.into_iter();
        let mut s_idx = 0usize;
        let total = filtered_prev.len().max(sep_slots.len());
        for pos in 0..total {
            if s_idx < sep_slots.len() && sep_slots[s_idx].0 == pos {
                out.push(sep_slots[s_idx].1.clone());
                s_idx += 1;
            } else if let Some(m) = mod_it.next() {
                out.push(m);
            }
        }
        while s_idx < sep_slots.len() {
            out.push(sep_slots[s_idx].1.clone());
            s_idx += 1;
        }
        out.extend(mod_it);
        out
    };
    let order = prof.order_mut(tier);
    sync_uid_order_with_visible(order, &merged);
    (*order != prev, notes)
}

fn clean_single_line(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| if c == '\r' || c == '\n' { ' ' } else { c })
        .collect();
    cleaned.trim().to_string()
}

pub fn set_steam_meta_cfg(cfg: &mut ModManagerConfig, meta: &SteamItemMeta) -> bool {
    let mut changed = false;
    let t = clean_single_line(&meta.title);
    if !t.is_empty() && cfg.steam_titles.get(&meta.id).map(|s| s.as_str()) != Some(t.as_str()) {
        cfg.steam_titles.insert(meta.id, t);
        changed = true;
    }
    let d = meta.description.trim();
    if !d.is_empty() && cfg.steam_descs.get(&meta.id).map(|s| s.as_str()) != Some(d) {
        cfg.steam_descs.insert(meta.id, d.to_string());
        changed = true;
    }
    let tags = clean_single_line(&meta.tags);
    if !tags.is_empty() && cfg.steam_tags.get(&meta.id).map(|s| s.as_str()) != Some(tags.as_str()) {
        cfg.steam_tags.insert(meta.id, tags);
        changed = true;
    }
    changed
}

/// Multi-source input package passed to [`build_mods_plan`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScannedPackage {
    pub uid: String,
    pub uid_hash: u64,
    pub steam_id: u64,
    pub tier: ModTier,
    pub source_kind: ModSourceKind,
    pub is_archive: bool,
    pub archive_restype: u16,
    pub archive_size_bytes: u64,
    pub has_manifest: bool,
    pub manifest: Option<crate::services::mod_manifest::ModManifest>,
    pub git_branch: String,
    pub install_path: String,
    pub acf_present_for_root: bool,
    pub acf_installed: Option<InstalledAcfEntry>,
    pub acf_time_updated: u64,
    pub hint_title: String,
    pub local_description: String,
    pub local_tags: String,
    pub files: Vec<ScannedFile>,
    pub misplaced_root_files: u32,
    /// Zero-based `PatchFileNNN` index for `userpatch.ini` entries (`Some(n)` => higher `n` wins by default).
    pub userpatch_index: Option<u32>,
}

impl ScannedPackage {
    pub fn from_scanned_mod(m: ScannedMod, keep_raw_id: bool) -> Self {
        let uid = format!("ws:{}", m.id);
        let uid_hash = if keep_raw_id && m.id != 0 {
            m.id
        } else {
            mod_uid_hash(&uid)
        };
        let source_kind = if m.acf_present_for_root {
            if m.acf_installed.is_some() {
                ModSourceKind::WorkshopAcf
            } else {
                ModSourceKind::WorkshopOrphan
            }
        } else {
            ModSourceKind::WorkshopScan
        };
        Self {
            uid,
            uid_hash,
            steam_id: m.id,
            tier: ModTier::Override,
            source_kind,
            is_archive: false,
            archive_restype: 0,
            archive_size_bytes: 0,
            has_manifest: false,
            manifest: None,
            git_branch: String::new(),
            install_path: m.install_path,
            acf_present_for_root: m.acf_present_for_root,
            acf_installed: m.acf_installed,
            acf_time_updated: m.acf_time_updated,
            hint_title: m.hint_title,
            local_description: m.local_description,
            local_tags: m.local_tags,
            files: m.files,
            misplaced_root_files: m.misplaced_root_files,
            userpatch_index: None,
        }
    }
}

/// Mounting descriptor for an active directory or archive package.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MountSpec {
    pub uid: String,
    pub uid_hash: u64,
    pub steam_id: u64,
    pub tier: ModTier,
    pub priority: u32,
    pub alias: String,
    pub alias_key: String,
    pub is_archive: bool,
    pub archive_restype: u16,
    pub disk_path: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModSummary {
    pub id: u64,
    pub uid: String,
    pub steam_id: u64,
    pub tier: ModTier,
    pub enabled: bool,
    pub mounted: bool,
    pub source: ModSource,
    pub source_kind: ModSourceKind,
    pub title_source: TitleSource,
    pub display_title: String,
    pub summary_desc: String,
    pub description: String,
    pub tags: String,
    pub version: String,
    pub author: String,
    pub git_branch: String,
    pub install_path: String,
    pub time_updated: u64,
    pub has_manifest: bool,
    pub is_archive: bool,
    pub requires: Vec<String>,
    pub load_after: Vec<String>,
    pub load_before: Vec<String>,
    pub incompatible: Vec<String>,
    pub dep_issue_count: u32,
    pub two_da_conflict_count: u32,
    pub override_files: u32,
    pub total_files: u32,
    pub size_bytes: u64,
    pub conflict_wins: u32,
    pub conflict_losses: u32,
    pub pin_wins: u32,
    pub pin_losses: u32,
    pub vanilla_shd_count: u32,
    pub uppercase_repaired: u32,
    pub nested_repaired: u32,
    pub misplaced_root_files: u32,
    pub oversized_resref_count: u32,
    pub buckets_mask: u16,
    pub sep_color: u8,
    pub sep_collapsed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkshopConflict {
    pub tier: ModTier,
    pub bucket: AliasBucket,
    pub filename: String,
    pub winner_id: u64,
    pub winner_uid: String,
    pub winner_is_local: bool,
    pub natural_winner_uid: String,
    pub natural_winner_is_local: bool,
    pub local_participates: bool,
    pub pinned_target: String,
    pub pin_stale: bool,
    pub shadowed_ids: Vec<u64>,
    pub shadowed_uids: Vec<String>,
    pub candidate_uids: Vec<String>,
    pub is_2da: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModOverrideFile {
    pub lower_name: String,
    pub lower_ext: String,
    pub disk_path: String,
    pub rel_depth: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkshopIndex {
    /// Per-mod override map: `uid_hash -> ("stem.ext" -> exact_disk_path)`.
    pub override_by_mod: BTreeMap<u64, BTreeMap<String, String>>,
    /// Per-mod list of mountable override entries (`stem.len() <= 16`).
    pub override_files_by_mod: BTreeMap<u64, Vec<ModOverrideFile>>,
    /// Per-archive filename exclusion set (`uid_hash -> {"stem.ext", ...}`) for `AddKeyTable` filter callbacks.
    pub archive_excluded_by_mod: BTreeMap<u64, BTreeSet<String>>,
    /// Filenames excluded from stock `OVERRIDE:` (`12_000_000`) because a lower-priority Override mod is pinned.
    pub excluded_local_override: BTreeSet<String>,
    /// Filenames excluded from stock `DEVELOPMENT:` (`71_000_000`) because a lower-priority Dev mod is pinned.
    pub excluded_local_dev: BTreeSet<String>,
    /// Non-override bucket entries pinned explicitly to local root (`bucket -> {"stem.ext", ...}`).
    pub bucket_local_pinned: BTreeMap<AliasBucket, BTreeSet<String>>,
    /// Non-override bucket entries pinned explicitly to a mod over local root (`bucket -> {"stem.ext", ...}`).
    pub bucket_mod_pinned_over_local: BTreeMap<AliasBucket, BTreeSet<String>>,
    /// Steam PublishedFileId -> `uid_hash` lookup for `CXWS_<steam_id>:` aliases.
    pub steam_id_to_hash: BTreeMap<u64, u64>,
    /// Archive lookup by `uid_hash` -> `(expected_restype, disk_path)` for `CXAR_<hash>` aliases.
    pub archive_by_hash: BTreeMap<u64, (u16, String)>,
    /// Merged non-override buckets: `bucket -> ("stem.ext" -> (winner_uid_hash, exact_disk_path))`.
    pub bucket_entries: BTreeMap<AliasBucket, BTreeMap<String, (u64, String)>>,
    /// Tier owning each winning non-override bucket entry (`bucket -> ("stem.ext" -> ModTier)`).
    pub bucket_tiers: BTreeMap<AliasBucket, BTreeMap<String, ModTier>>,
    /// Pre-sorted per-bucket file list for `GetDirectoryAndWorkshopList`.
    pub bucket_files: BTreeMap<AliasBucket, Vec<ModOverrideFile>>,
}

impl WorkshopIndex {
    #[inline]
    pub fn has_any_keytable_exclusions(&self) -> bool {
        !self.archive_excluded_by_mod.is_empty()
            || !self.excluded_local_override.is_empty()
            || !self.excluded_local_dev.is_empty()
    }

    #[inline]
    pub fn is_archive_excluded(&self, mod_hash: u64) -> bool {
        self.archive_excluded_by_mod
            .get(&mod_hash)
            .is_some_and(|s| !s.is_empty())
    }

    #[inline]
    pub fn is_archive_file_excluded(&self, mod_hash: u64, lower_name: &str) -> bool {
        self.archive_excluded_by_mod
            .get(&mod_hash)
            .is_some_and(|s| s.contains(lower_name))
    }

    #[inline]
    pub fn is_local_override_excluded(&self, lower_name: &str) -> bool {
        self.excluded_local_override.contains(lower_name)
    }

    #[inline]
    pub fn is_local_dev_excluded(&self, lower_name: &str) -> bool {
        self.excluded_local_dev.contains(lower_name)
    }

    #[inline]
    pub fn is_bucket_local_pinned(&self, bucket: AliasBucket, lower_name: &str) -> bool {
        self.bucket_local_pinned
            .get(&bucket)
            .is_some_and(|s| s.contains(lower_name))
    }

    #[inline]
    pub fn is_bucket_mod_pinned_over_local(&self, bucket: AliasBucket, lower_name: &str) -> bool {
        self.bucket_mod_pinned_over_local
            .get(&bucket)
            .is_some_and(|s| s.contains(lower_name))
    }

    pub fn lookup_mod_override(&self, mod_hash: u64, stem_lower: &str, ext_lower: &str) -> Option<&str> {
        let map = self.override_by_mod.get(&mod_hash)?;
        let key = format!("{stem_lower}.{ext_lower}");
        map.get(&key).map(|s| s.as_str())
    }

    pub fn lookup_mod_override_key(&self, mod_hash: u64, lower_name: &str) -> Option<&str> {
        self.override_by_mod
            .get(&mod_hash)?
            .get(lower_name)
            .map(|s| s.as_str())
    }

    pub fn lookup_parsed_alias_key(&self, alias: ParsedModAlias, lower_name: &str) -> Option<&str> {
        match alias {
            ParsedModAlias::Workshop(steam_id) => {
                let h = self.steam_id_to_hash.get(&steam_id).copied().unwrap_or(steam_id);
                self.lookup_mod_override_key(h, lower_name)
            }
            ParsedModAlias::OverrideHash(h) | ParsedModAlias::DevHash(h) => {
                self.lookup_mod_override_key(h, lower_name)
            }
            ParsedModAlias::ArchiveHash(_) => None,
        }
    }

    pub fn lookup_archive_path(&self, mod_hash: u64, res_type: u16) -> Option<&str> {
        let (expected_rt, path) = self.archive_by_hash.get(&mod_hash)?;
        if *expected_rt == res_type {
            Some(path.as_str())
        } else {
            None
        }
    }

    pub fn mod_override_files(&self, mod_hash: u64) -> &[ModOverrideFile] {
        self.override_files_by_mod
            .get(&mod_hash)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    pub fn lookup_bucket(&self, bucket: AliasBucket, stem_lower: &str, ext_lower: &str) -> Option<&str> {
        let map = self.bucket_entries.get(&bucket)?;
        let key = format!("{stem_lower}.{ext_lower}");
        map.get(&key).map(|(_, p)| p.as_str())
    }

    pub fn lookup_bucket_key(&self, bucket: AliasBucket, lower_name: &str) -> Option<&str> {
        self.bucket_entries
            .get(&bucket)?
            .get(lower_name)
            .map(|(_, p)| p.as_str())
    }

    pub fn bucket_files(&self, bucket: AliasBucket) -> &[ModOverrideFile] {
        self.bucket_files
            .get(&bucket)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    pub fn bucket_tier(&self, bucket: AliasBucket, lower_name: &str) -> Option<ModTier> {
        self.bucket_tiers.get(&bucket)?.get(lower_name).copied()
    }

    /// Merge independently computed `Override` and `Development` tier indexes into one combined lookup index.
    pub fn merge_committed(ovr: &Self, dev: &Self) -> Self {
        let mut out = ovr.clone();
        for (&h, map) in &dev.override_by_mod {
            out.override_by_mod.insert(h, map.clone());
        }
        for (&h, list) in &dev.override_files_by_mod {
            out.override_files_by_mod.insert(h, list.clone());
        }
        for (&h, ex) in &dev.archive_excluded_by_mod {
            out.archive_excluded_by_mod.insert(h, ex.clone());
        }
        for name in &dev.excluded_local_override {
            out.excluded_local_override.insert(name.clone());
        }
        for name in &dev.excluded_local_dev {
            out.excluded_local_dev.insert(name.clone());
        }
        for (&sid, &h) in &dev.steam_id_to_hash {
            out.steam_id_to_hash.insert(sid, h);
        }
        for (&h, spec) in &dev.archive_by_hash {
            out.archive_by_hash.insert(h, spec.clone());
        }
        for (&bucket, dev_map) in &dev.bucket_entries {
            let out_map = out.bucket_entries.entry(bucket).or_default();
            let tier_map = out.bucket_tiers.entry(bucket).or_default();
            for (lower_name, (h, disk_path)) in dev_map {
                out_map.insert(lower_name.clone(), (*h, disk_path.clone()));
                tier_map.insert(
                    lower_name.clone(),
                    dev.bucket_tier(bucket, lower_name)
                        .unwrap_or(ModTier::Development),
                );
                if let Some(s) = out.bucket_local_pinned.get_mut(&bucket) {
                    s.remove(lower_name);
                }
                if let Some(s) = out.bucket_mod_pinned_over_local.get_mut(&bucket) {
                    s.remove(lower_name);
                }
            }
        }
        for (&bucket, local_pins) in &dev.bucket_local_pinned {
            for lower_name in local_pins {
                if let Some(map) = out.bucket_entries.get_mut(&bucket) {
                    map.remove(lower_name);
                }
                if let Some(tmap) = out.bucket_tiers.get_mut(&bucket) {
                    tmap.remove(lower_name);
                }
                if let Some(s) = out.bucket_mod_pinned_over_local.get_mut(&bucket) {
                    s.remove(lower_name);
                }
                out.bucket_local_pinned
                    .entry(bucket)
                    .or_default()
                    .insert(lower_name.clone());
            }
        }
        for (&bucket, mod_pins) in &dev.bucket_mod_pinned_over_local {
            for lower_name in mod_pins {
                if let Some(s) = out.bucket_local_pinned.get_mut(&bucket) {
                    s.remove(lower_name);
                }
                out.bucket_mod_pinned_over_local
                    .entry(bucket)
                    .or_default()
                    .insert(lower_name.clone());
            }
        }

        let mut meta_map: BTreeMap<(AliasBucket, String), ModOverrideFile> = BTreeMap::new();
        for (&bucket, files) in &ovr.bucket_files {
            for f in files {
                meta_map.insert((bucket, f.lower_name.clone()), f.clone());
            }
        }
        for (&bucket, files) in &dev.bucket_files {
            for f in files {
                meta_map.insert((bucket, f.lower_name.clone()), f.clone());
            }
        }
        populate_bucket_files(&mut out, &meta_map);
        out
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkshopPlan {
    pub mods: Vec<ModSummary>,
    pub visible_order: Vec<u64>,
    pub mount_order_ids: Vec<u64>,
    pub override_visible_uids: Vec<String>,
    pub dev_visible_uids: Vec<String>,
    pub override_mount_order: Vec<u64>,
    pub dev_mount_order: Vec<u64>,
    pub mount_specs: BTreeMap<u64, MountSpec>,
    pub conflicts: Vec<WorkshopConflict>,
    pub unmatched_pins: Vec<UnmatchedFilePin>,
    pub dep_issues: Vec<crate::services::mod_manifest::DepIssue>,
    pub index: WorkshopIndex,
    pub override_index: WorkshopIndex,
    pub dev_index: WorkshopIndex,
    pub mounted_override_files: u32,
    pub mounted_dev_files: u32,
    pub two_da_conflicts: u32,
    pub file_pin_count: u32,
    pub stale_pin_count: u32,
    pub dev_master_off: bool,
}

/// Build single-tier mount plan using legacy inputs (preserves backwards compatibility for tests).
pub fn build_workshop_plan(
    scanned: &[ScannedMod],
    cfg: &WorkshopUserConfig,
    priority_mode: PriorityMode,
    local_override_files: &BTreeSet<String>,
) -> WorkshopPlan {
    let migrated = migrate_legacy_workshop_cfg(cfg);
    let pkgs: Vec<ScannedPackage> = scanned
        .iter()
        .cloned()
        .map(|m| ScannedPackage::from_scanned_mod(m, true))
        .collect();
    let empty_dev = BTreeSet::new();
    build_mods_plan(
        &pkgs,
        &migrated,
        priority_mode,
        PriorityMode::BelowOverride,
        local_override_files,
        &empty_dev,
    )
}

fn to_dep_node(pkg: &ScannedPackage, title: &str) -> crate::services::mod_manifest::DepNode {
    let man = pkg.manifest.as_ref();
    crate::services::mod_manifest::DepNode {
        uid: pkg.uid.clone(),
        manifest_id: man.and_then(|m| m.id.clone()),
        display_name: title.to_string(),
        priority: man.and_then(|m| m.priority).unwrap_or(0),
        requires: man.map(|m| m.requires.clone()).unwrap_or_default(),
        load_after: man.map(|m| m.load_after.clone()).unwrap_or_default(),
        load_before: man.map(|m| m.load_before.clone()).unwrap_or_default(),
        incompatible: man.map(|m| m.incompatible.clone()).unwrap_or_default(),
    }
}

fn resolve_pkg_title(pkg: &ScannedPackage, cfg: &ModManagerConfig) -> (String, TitleSource) {
    if let Some(t) = cfg.titles.get(&pkg.uid).filter(|t| !t.trim().is_empty()) {
        return (t.clone(), TitleSource::Custom);
    }
    if let Some(man) = &pkg.manifest
        && let Some(t) = man.name.as_ref().filter(|t| !t.trim().is_empty())
    {
        return (t.clone(), TitleSource::Manifest);
    }
    if pkg.steam_id > 0
        && let Some(t) = cfg
            .steam_titles
            .get(&pkg.steam_id)
            .filter(|t| !t.trim().is_empty())
    {
        return (t.clone(), TitleSource::Steam);
    }
    if !pkg.hint_title.trim().is_empty() {
        return (pkg.hint_title.clone(), TitleSource::LocalHint);
    }
    if pkg.steam_id > 0 {
        (format!("Workshop #{}", pkg.steam_id), TitleSource::Fallback)
    } else {
        (base_name(&pkg.install_path).to_string(), TitleSource::Fallback)
    }
}

fn exclude_override_entry_for_mod(
    index: &mut WorkshopIndex,
    mod_hash: u64,
    is_archive: bool,
    filename: &str,
) -> bool {
    if is_archive {
        return index
            .archive_excluded_by_mod
            .entry(mod_hash)
            .or_default()
            .insert(filename.to_string());
    }
    let mut removed_mounted = false;
    if let Some(map) = index.override_by_mod.get_mut(&mod_hash) {
        map.remove(filename);
    }
    if let Some(list) = index.override_files_by_mod.get_mut(&mod_hash) {
        let before = list.len();
        list.retain(|f| f.lower_name != filename);
        removed_mounted = list.len() != before;
    }
    removed_mounted
}

fn populate_bucket_files(
    index: &mut WorkshopIndex,
    bucket_meta: &BTreeMap<(AliasBucket, String), ModOverrideFile>,
) {
    index.bucket_files.clear();
    for (&bucket, map) in &index.bucket_entries {
        let mut files = Vec::with_capacity(map.len());
        for (lower_name, (_, disk_path)) in map {
            if let Some(meta) = bucket_meta.get(&(bucket, lower_name.clone())) {
                files.push(meta.clone());
            } else {
                let (_, ext_lower) = lower_name
                    .rsplit_once('.')
                    .map(|(s, e)| (s, e))
                    .unwrap_or((lower_name.as_str(), ""));
                files.push(ModOverrideFile {
                    lower_name: lower_name.clone(),
                    lower_ext: ext_lower.to_string(),
                    disk_path: disk_path.clone(),
                    rel_depth: 0,
                });
            }
        }
        files.sort_by(|a, b| a.lower_name.cmp(&b.lower_name));
        index.bucket_files.insert(bucket, files);
    }
}

/// Process one tier (`Override` or `Development`) uniformly into `plan`.
#[allow(clippy::too_many_arguments)]
fn plan_one_tier(
    tier: ModTier,
    pkgs: &[&ScannedPackage],
    order: &[String],
    disabled: &BTreeSet<String>,
    priority_mode: PriorityMode,
    local_tier_files: &BTreeSet<String>,
    dev_master_off: bool,
    cfg: &ModManagerConfig,
    all_active_deps: &[crate::services::mod_manifest::DepNode],
    all_dep_universe: &[crate::services::mod_manifest::DepNode],
    incomp_seen: &mut BTreeSet<(String, String)>,
    plan: &mut WorkshopPlan,
) {
    let mut order_rank: BTreeMap<&str, usize> = BTreeMap::new();
    for (idx, uid) in order.iter().enumerate() {
        order_rank.insert(uid.as_str(), idx);
    }

    enum TierItem<'a> {
        Pkg(&'a ScannedPackage),
        Sep(&'a str, &'a SeparatorSpec),
    }

    impl<'a> TierItem<'a> {
        fn uid(&self) -> &str {
            match self {
                Self::Pkg(p) => &p.uid,
                Self::Sep(uid, _) => uid,
            }
        }

        fn userpatch_index(&self) -> Option<u32> {
            match self {
                Self::Pkg(p) => p.userpatch_index,
                Self::Sep(_, _) => None,
            }
        }
    }

    let default_prof = ModProfile::default();
    let prof = cfg.active_profile_ref().unwrap_or(&default_prof);
    let mut items: Vec<TierItem<'_>> = Vec::with_capacity(pkgs.len() + prof.separators.len());
    for &p in pkgs {
        items.push(TierItem::Pkg(p));
    }
    for (uid, sep) in &prof.separators {
        if sep.tier == tier {
            items.push(TierItem::Sep(uid.as_str(), sep));
        }
    }
    items.sort_by(|a, b| {
        let au = a.uid();
        let bu = b.uid();
        match (order_rank.get(au), order_rank.get(bu)) {
            (Some(ra), Some(rb)) => ra.cmp(rb).then_with(|| au.cmp(bu)),
            (Some(_), None) => core::cmp::Ordering::Less,
            (None, Some(_)) => core::cmp::Ordering::Greater,
            (None, None) => match (a.userpatch_index(), b.userpatch_index()) {
                (Some(ia), Some(ib)) => ib.cmp(&ia).then_with(|| au.cmp(bu)),
                (Some(_), None) => core::cmp::Ordering::Less,
                (None, Some(_)) => core::cmp::Ordering::Greater,
                (None, None) => au.cmp(bu),
            },
        }
    });

    let mut contributors: BTreeMap<(AliasBucket, String), Vec<(u64, String)>> = BTreeMap::new();
    let mut bucket_disk_info: BTreeMap<(AliasBucket, String, u64), ModOverrideFile> = BTreeMap::new();
    let mut tier_bucket_meta: BTreeMap<(AliasBucket, String), ModOverrideFile> = BTreeMap::new();
    let mut tier_index = WorkshopIndex::default();
    let mut seen_in_tier: BTreeSet<(AliasBucket, String)> = BTreeSet::new();
    let mut active_mod_uids: BTreeSet<String> = BTreeSet::new();
    let mut archive_hashes: BTreeSet<u64> = BTreeSet::new();
    let mut matched_pin_keys: BTreeSet<(AliasBucket, String)> = BTreeSet::new();
    let mut mod_idx_by_hash: BTreeMap<u64, usize> = BTreeMap::new();
    let mut tier_active_deps: Vec<crate::services::mod_manifest::DepNode> = Vec::new();
    let mut tier_mount_candidates: Vec<&ScannedPackage> = Vec::new();

    for item in &items {
        let m = match item {
            TierItem::Sep(uid, sep) => {
                let uid_hash = mod_uid_hash(uid);
                match tier {
                    ModTier::Override => {
                        plan.visible_order.push(uid_hash);
                        plan.override_visible_uids.push((*uid).to_string());
                    }
                    ModTier::Development => {
                        plan.dev_visible_uids.push((*uid).to_string());
                    }
                }
                plan.mods.push(ModSummary {
                    id: uid_hash,
                    uid: (*uid).to_string(),
                    steam_id: 0,
                    tier,
                    enabled: true,
                    mounted: false,
                    source: ModSource::DirectoryScan,
                    source_kind: ModSourceKind::Separator,
                    title_source: TitleSource::Custom,
                    display_title: sep.title.clone(),
                    summary_desc: String::from("separator"),
                    description: String::new(),
                    tags: String::new(),
                    version: String::new(),
                    author: String::new(),
                    git_branch: String::new(),
                    install_path: String::new(),
                    time_updated: 0,
                    has_manifest: false,
                    is_archive: false,
                    requires: Vec::new(),
                    load_after: Vec::new(),
                    load_before: Vec::new(),
                    incompatible: Vec::new(),
                    dep_issue_count: 0,
                    two_da_conflict_count: 0,
                    override_files: 0,
                    total_files: 0,
                    size_bytes: 0,
                    conflict_wins: 0,
                    conflict_losses: 0,
                    pin_wins: 0,
                    pin_losses: 0,
                    vanilla_shd_count: 0,
                    uppercase_repaired: 0,
                    nested_repaired: 0,
                    misplaced_root_files: 0,
                    oversized_resref_count: 0,
                    buckets_mask: 0,
                    sep_color: sep.color % SEPARATOR_COLOR_COUNT,
                    sep_collapsed: sep.collapsed,
                });
                continue;
            }
            TierItem::Pkg(p) => *p,
        };
        let legacy_source = match m.source_kind {
            ModSourceKind::WorkshopAcf => ModSource::Subscribed,
            ModSourceKind::WorkshopOrphan => ModSource::OrphanOnDisk,
            _ => ModSource::DirectoryScan,
        };
        let enabled = !m.source_kind.is_orphan() && !disabled.contains(&m.uid);
        let mounted = enabled && (tier == ModTier::Override || !dev_master_off);
        let (display_title, title_source) = resolve_pkg_title(m, cfg);

        let description = if m.steam_id > 0 {
            cfg.steam_descs
                .get(&m.steam_id)
                .filter(|d| !d.trim().is_empty())
                .cloned()
        } else {
            None
        }
        .or_else(|| {
            m.manifest
                .as_ref()
                .and_then(|man| man.description.clone())
                .filter(|d| !d.trim().is_empty())
        })
        .unwrap_or_else(|| m.local_description.clone());

        let tags = if m.steam_id > 0 {
            cfg.steam_tags
                .get(&m.steam_id)
                .filter(|t| !t.trim().is_empty())
                .cloned()
        } else {
            None
        }
        .or_else(|| {
            m.manifest
                .as_ref()
                .filter(|man| !man.tags.is_empty())
                .map(|man| man.tags.join(", "))
        })
        .unwrap_or_else(|| m.local_tags.clone());

        let version = m
            .manifest
            .as_ref()
            .and_then(|man| man.version.clone())
            .unwrap_or_default();
        let author = m
            .manifest
            .as_ref()
            .and_then(|man| man.author.clone())
            .unwrap_or_default();

        if m.steam_id > 0 {
            tier_index.steam_id_to_hash.insert(m.steam_id, m.uid_hash);
        }

        let mut mod_override_best: BTreeMap<String, (u8, String, String)> = BTreeMap::new();
        let mut mod_seen_bucket: BTreeMap<(AliasBucket, String), (u8, String, String)> =
            BTreeMap::new();

        let mut total_files = 0u32;
        let mut disk_size_sum = if m.is_archive { m.archive_size_bytes } else { 0 };
        let mut vanilla_shd_count = 0u32;
        let mut uppercase_repaired = 0u32;
        let mut nested_repaired = 0u32;
        let mut oversized_resref_count = 0u32;
        let mut buckets_mask = 0u16;

        for f in &m.files {
            if tier == ModTier::Override && f.bucket == AliasBucket::Development {
                continue;
            }
            let is_tier_mount_bucket = f.bucket == AliasBucket::Override
                || (tier == ModTier::Development && f.bucket == AliasBucket::Development);
            total_files = total_files.saturating_add(1);
            if !m.is_archive {
                disk_size_sum = disk_size_sum.saturating_add(f.size_bytes);
            }
            buckets_mask |= f.bucket.bit_mask();
            if is_vanilla_shader(&f.stem_lower, &f.ext_lower) {
                vanilla_shd_count = vanilla_shd_count.saturating_add(1);
            }
            if f.had_uppercase {
                uppercase_repaired = uppercase_repaired.saturating_add(1);
            }
            if f.had_nested_subdir && is_tier_mount_bucket {
                nested_repaired = nested_repaired.saturating_add(1);
            }
            if is_tier_mount_bucket && f.stem_lower.len() > 16 {
                oversized_resref_count = oversized_resref_count.saturating_add(1);
            }
            if !mounted {
                continue;
            }

            let key_name = format!("{}.{}", f.stem_lower, f.ext_lower);
            if is_tier_mount_bucket {
                let replace = match mod_override_best.get(&key_name) {
                    None => true,
                    Some((d, prev_p, _)) => {
                        (f.rel_depth, f.exact_disk_path.as_str()) < (*d, prev_p.as_str())
                    }
                };
                if replace {
                    mod_override_best.insert(
                        key_name,
                        (f.rel_depth, f.exact_disk_path.clone(), f.ext_lower.clone()),
                    );
                }
            } else if !m.is_archive && f.bucket != AliasBucket::Development {
                let bkey = (f.bucket, key_name);
                let replace = match mod_seen_bucket.get(&bkey) {
                    None => true,
                    Some((d, prev_p, _)) => {
                        (f.rel_depth, f.exact_disk_path.as_str()) < (*d, prev_p.as_str())
                    }
                };
                if replace {
                    mod_seen_bucket.insert(
                        bkey,
                        (f.rel_depth, f.exact_disk_path.clone(), f.ext_lower.clone()),
                    );
                }
            }
        }

        let size_bytes = if m.is_archive {
            m.archive_size_bytes
        } else {
            m.acf_installed
                .as_ref()
                .map(|a| a.size)
                .filter(|&s| s > 0)
                .unwrap_or(disk_size_sum)
        };

        let archive_entry_count = mod_override_best.len() as u32;
        let mut mountable_override_files = 0u32;
        if mounted && !mod_override_best.is_empty() {
            let mut path_map = BTreeMap::new();
            let mut file_list = Vec::with_capacity(mod_override_best.len());
            for (lower_name, (rel_depth, disk_path, lower_ext)) in mod_override_best {
                let stem_len = lower_name.len().saturating_sub(lower_ext.len() + 1);
                let mountable = m.is_archive || stem_len <= 16;
                if mountable {
                    contributors
                        .entry((AliasBucket::Override, lower_name.clone()))
                        .or_default()
                        .push((m.uid_hash, m.uid.clone()));
                }
                if !m.is_archive && stem_len <= 16 {
                    path_map.insert(lower_name.clone(), disk_path.clone());
                    file_list.push(ModOverrideFile {
                        lower_name,
                        lower_ext,
                        disk_path,
                        rel_depth,
                    });
                }
            }
            let added_count = if m.is_archive {
                archive_entry_count
            } else {
                file_list.len() as u32
            };
            mountable_override_files = added_count;
            match tier {
                ModTier::Override => {
                    plan.mounted_override_files =
                        plan.mounted_override_files.saturating_add(added_count);
                }
                ModTier::Development => {
                    plan.mounted_dev_files = plan.mounted_dev_files.saturating_add(added_count);
                }
            }
            if !m.is_archive {
                if !file_list.is_empty() {
                    tier_index.override_by_mod.insert(m.uid_hash, path_map);
                    tier_index.override_files_by_mod.insert(m.uid_hash, file_list);
                    tier_mount_candidates.push(m);
                }
            } else {
                tier_index
                    .archive_by_hash
                    .insert(m.uid_hash, (m.archive_restype, m.install_path.clone()));
                tier_mount_candidates.push(m);
            }
        } else if mounted && m.is_archive {
            tier_index
                .archive_by_hash
                .insert(m.uid_hash, (m.archive_restype, m.install_path.clone()));
            tier_mount_candidates.push(m);
        }

        if mounted {
            active_mod_uids.insert(m.uid.clone());
            if m.is_archive {
                archive_hashes.insert(m.uid_hash);
            }
            for ((bucket, lower_name), (rel_depth, disk_path, lower_ext)) in mod_seen_bucket {
                if (tier == ModTier::Override && bucket == AliasBucket::Development)
                    || (tier == ModTier::Development
                        && dev_master_off
                        && bucket != AliasBucket::Override)
                {
                    continue;
                }
                contributors
                    .entry((bucket, lower_name.clone()))
                    .or_default()
                    .push((m.uid_hash, m.uid.clone()));
                let meta = ModOverrideFile {
                    lower_name: lower_name.clone(),
                    lower_ext,
                    disk_path: disk_path.clone(),
                    rel_depth,
                };
                bucket_disk_info.insert((bucket, lower_name.clone(), m.uid_hash), meta.clone());
                let bucket_map = tier_index.bucket_entries.entry(bucket).or_default();
                let first_in_tier = seen_in_tier.insert((bucket, lower_name.clone()));
                if first_in_tier {
                    bucket_map.insert(lower_name.clone(), (m.uid_hash, disk_path));
                    tier_index
                        .bucket_tiers
                        .entry(bucket)
                        .or_default()
                        .insert(lower_name.clone(), tier);
                    tier_bucket_meta.insert((bucket, lower_name), meta);
                }
            }
            tier_active_deps.push(to_dep_node(m, &display_title));
        }

        let summary_desc = if buckets_mask == 0 {
            if m.misplaced_root_files > 0 {
                format!("{} file(s) in mod root (not inside override/)", m.misplaced_root_files)
            } else {
                String::from("Empty or non-resource package")
            }
        } else if m.is_archive {
            format!("archive ({total_files} entries)")
        } else {
            format_buckets_summary(buckets_mask)
        };

        let idx = plan.mods.len();
        mod_idx_by_hash.insert(m.uid_hash, idx);
        match tier {
            ModTier::Override => {
                plan.visible_order.push(m.uid_hash);
                plan.override_visible_uids.push(m.uid.clone());
            }
            ModTier::Development => {
                plan.dev_visible_uids.push(m.uid.clone());
            }
        }
        let man = m.manifest.as_ref();
        plan.mods.push(ModSummary {
            id: m.uid_hash,
            uid: m.uid.clone(),
            steam_id: m.steam_id,
            tier,
            enabled,
            mounted,
            source: legacy_source,
            source_kind: m.source_kind,
            title_source,
            display_title,
            summary_desc,
            description,
            tags,
            version,
            author,
            git_branch: m.git_branch.clone(),
            install_path: m.install_path.clone(),
            time_updated: m
                .acf_installed
                .as_ref()
                .map(|a| a.time_updated)
                .filter(|&t| t > 0)
                .unwrap_or(m.acf_time_updated),
            has_manifest: m.has_manifest,
            is_archive: m.is_archive,
            requires: man.map(|x| x.requires.clone()).unwrap_or_default(),
            load_after: man.map(|x| x.load_after.clone()).unwrap_or_default(),
            load_before: man.map(|x| x.load_before.clone()).unwrap_or_default(),
            incompatible: man.map(|x| x.incompatible.clone()).unwrap_or_default(),
            dep_issue_count: 0,
            two_da_conflict_count: 0,
            override_files: if m.is_archive {
                total_files
            } else {
                mountable_override_files
            },
            total_files,
            size_bytes,
            conflict_wins: 0,
            conflict_losses: 0,
            pin_wins: 0,
            pin_losses: 0,
            vanilla_shd_count,
            uppercase_repaired,
            nested_repaired,
            misplaced_root_files: m.misplaced_root_files,
            oversized_resref_count,
            buckets_mask,
            sep_color: 0,
            sep_collapsed: false,
        });
    }

    let dec_mounted = |plan: &mut WorkshopPlan| match tier {
        ModTier::Override => {
            plan.mounted_override_files = plan.mounted_override_files.saturating_sub(1);
        }
        ModTier::Development => {
            plan.mounted_dev_files = plan.mounted_dev_files.saturating_sub(1);
        }
    };

    // Intra-tier conflict detection + per-file pin overrides + local root comparison + 2DA tracking.
    for ((bucket, filename), list) in contributors {
        let local_has = bucket == AliasBucket::Override && local_tier_files.contains(&filename);
        let pin_key = FilePinKey {
            tier,
            bucket,
            filename: filename.clone(),
        };
        let pin_target_opt = prof.file_pins.get(&pin_key);
        let non_ovr_pin = bucket != AliasBucket::Override && pin_target_opt.is_some();
        if list.len() < 2 && !local_has && !non_ovr_pin {
            continue;
        }
        let (nat_id, nat_uid, nat_is_local, nat_shadowed) =
            if local_has && priority_mode == PriorityMode::BelowOverride {
                (0u64, String::new(), true, list.clone())
            } else {
                (list[0].0, list[0].1.clone(), false, list[1..].to_vec())
            };
        let candidate_uids: Vec<String> = list.iter().map(|(_, u)| u.clone()).collect();

        let mut pinned_target = String::new();
        let mut pin_stale = false;
        let (winner_id, winner_uid, winner_is_local, shadowed) =
            if let Some(target) = pin_target_opt {
                matched_pin_keys.insert((bucket, filename.clone()));
                pinned_target = target.clone();
                if target == LOCAL_PIN_TARGET {
                    if bucket != AliasBucket::Override || local_has {
                        if bucket == AliasBucket::Override {
                            for (h, _) in &list {
                                if exclude_override_entry_for_mod(
                                    &mut tier_index,
                                    *h,
                                    archive_hashes.contains(h),
                                    &filename,
                                ) {
                                    dec_mounted(plan);
                                }
                            }
                        } else {
                            if let Some(map) = tier_index.bucket_entries.get_mut(&bucket) {
                                map.remove(&filename);
                            }
                            if let Some(tmap) = tier_index.bucket_tiers.get_mut(&bucket) {
                                tmap.remove(&filename);
                            }
                            tier_bucket_meta.remove(&(bucket, filename.clone()));
                            tier_index
                                .bucket_local_pinned
                                .entry(bucket)
                                .or_default()
                                .insert(filename.clone());
                        }
                        (0u64, String::new(), true, list.clone())
                    } else {
                        pin_stale = true;
                        (nat_id, nat_uid.clone(), nat_is_local, nat_shadowed)
                    }
                } else if let Some(pos) = list.iter().position(|(_, u)| u == target) {
                    let (win_h, ref win_u) = list[pos];
                    if bucket == AliasBucket::Override {
                        for (h, _) in &list[..pos] {
                            if exclude_override_entry_for_mod(
                                &mut tier_index,
                                *h,
                                archive_hashes.contains(h),
                                &filename,
                            ) {
                                dec_mounted(plan);
                            }
                        }
                        if local_has && priority_mode == PriorityMode::BelowOverride {
                            match tier {
                                ModTier::Override => {
                                    tier_index.excluded_local_override.insert(filename.clone());
                                }
                                ModTier::Development => {
                                    tier_index.excluded_local_dev.insert(filename.clone());
                                }
                            }
                        }
                    } else {
                        if let Some(meta) = bucket_disk_info.get(&(bucket, filename.clone(), win_h)) {
                            tier_index
                                .bucket_entries
                                .entry(bucket)
                                .or_default()
                                .insert(filename.clone(), (win_h, meta.disk_path.clone()));
                            tier_index
                                .bucket_tiers
                                .entry(bucket)
                                .or_default()
                                .insert(filename.clone(), tier);
                            tier_bucket_meta.insert((bucket, filename.clone()), meta.clone());
                        }
                        tier_index
                            .bucket_mod_pinned_over_local
                            .entry(bucket)
                            .or_default()
                            .insert(filename.clone());
                    }
                    let sh: Vec<(u64, String)> = list
                        .iter()
                        .enumerate()
                        .filter(|&(idx, _)| idx != pos)
                        .map(|(_, pair)| pair.clone())
                        .collect();
                    (win_h, win_u.clone(), false, sh)
                } else {
                    pin_stale = true;
                    (nat_id, nat_uid.clone(), nat_is_local, nat_shadowed)
                }
            } else {
                (nat_id, nat_uid.clone(), nat_is_local, nat_shadowed)
            };

        let is_2da = filename.ends_with(".2da");
        if is_2da {
            plan.two_da_conflicts = plan.two_da_conflicts.saturating_add(1);
        }

        if !winner_is_local
            && (!shadowed.is_empty() || local_has)
            && let Some(&wi) = mod_idx_by_hash.get(&winner_id)
        {
            plan.mods[wi].conflict_wins = plan.mods[wi].conflict_wins.saturating_add(1);
            if is_2da {
                plan.mods[wi].two_da_conflict_count =
                    plan.mods[wi].two_da_conflict_count.saturating_add(1);
            }
        }
        if !pinned_target.is_empty() && !pin_stale {
            if !winner_is_local
                && let Some(&wi) = mod_idx_by_hash.get(&winner_id)
            {
                plan.mods[wi].pin_wins = plan.mods[wi].pin_wins.saturating_add(1);
            }
            if (nat_is_local != winner_is_local || nat_uid != winner_uid)
                && !nat_is_local
                && let Some(&nat_idx) = mod_idx_by_hash.get(&nat_id)
            {
                plan.mods[nat_idx].pin_losses = plan.mods[nat_idx].pin_losses.saturating_add(1);
            }
        }
        if pin_stale {
            plan.stale_pin_count = plan.stale_pin_count.saturating_add(1);
        }

        let mut shadowed_ids = Vec::with_capacity(shadowed.len());
        let mut shadowed_uids = Vec::with_capacity(shadowed.len());
        for (sid, suid) in shadowed {
            if let Some(&si) = mod_idx_by_hash.get(&sid) {
                plan.mods[si].conflict_losses = plan.mods[si].conflict_losses.saturating_add(1);
                if is_2da {
                    plan.mods[si].two_da_conflict_count =
                        plan.mods[si].two_da_conflict_count.saturating_add(1);
                }
            }
            shadowed_ids.push(sid);
            shadowed_uids.push(suid);
        }

        plan.conflicts.push(WorkshopConflict {
            tier,
            bucket,
            filename,
            winner_id,
            winner_uid,
            winner_is_local,
            natural_winner_uid: nat_uid,
            natural_winner_is_local: nat_is_local,
            local_participates: local_has
                || (bucket != AliasBucket::Override
                    && (winner_is_local || pin_target_opt.is_some_and(|t| t == LOCAL_PIN_TARGET))),
            pinned_target,
            pin_stale,
            shadowed_ids,
            shadowed_uids,
            candidate_uids,
            is_2da,
        });
    }

    // Track profile pins whose files are not currently part of an overlap in this tier.
    if !(tier == ModTier::Development && dev_master_off) {
        for (pin_key, target) in &prof.file_pins {
            if pin_key.tier != tier
                || matched_pin_keys.contains(&(pin_key.bucket, pin_key.filename.clone()))
            {
                continue;
            }
            let target_active = if target == LOCAL_PIN_TARGET {
                pin_key.bucket != AliasBucket::Override || local_tier_files.contains(&pin_key.filename)
            } else {
                active_mod_uids.contains(target)
            };
            if !target_active {
                plan.stale_pin_count = plan.stale_pin_count.saturating_add(1);
            }
            plan.unmatched_pins.push(UnmatchedFilePin {
                tier,
                bucket: pin_key.bucket,
                filename: pin_key.filename.clone(),
                pinned_target: target.clone(),
                target_active,
            });
        }
    }

    // Dependency validation across active mods in this tier (with cross-tier active universe for requires/incompatible).
    if !(tier == ModTier::Development && dev_master_off) {
        let issues = crate::services::mod_manifest::validate_tier_dependencies(
            &tier_active_deps,
            all_active_deps,
            all_dep_universe,
            Some(tier == ModTier::Override),
            incomp_seen,
        );
        for iss in issues {
            if let Some(node) = tier_active_deps.iter().find(|n| n.uid == iss.mod_uid) {
                let h = pkgs
                    .iter()
                    .find(|p| p.uid == node.uid)
                    .map(|p| p.uid_hash)
                    .unwrap_or_else(|| mod_uid_hash(&node.uid));
                if let Some(&mi) = mod_idx_by_hash.get(&h) {
                    plan.mods[mi].dep_issue_count =
                        plan.mods[mi].dep_issue_count.saturating_add(1);
                }
            }
            plan.dep_issues.push(iss);
        }
    }

    // Mount order: lowest priority first -> highest last so ascending priorities match Active top-wins order.
    let base_prio = match (tier, priority_mode) {
        (ModTier::Override, PriorityMode::BelowOverride) => PRIORITY_BAND_BELOW_OVERRIDE,
        (ModTier::Override, PriorityMode::AboveOverride) => PRIORITY_BAND_ABOVE_OVERRIDE,
        (ModTier::Development, PriorityMode::BelowOverride) => DEV_PRIORITY_BAND_BELOW_ROOT,
        (ModTier::Development, PriorityMode::AboveOverride) => DEV_PRIORITY_BAND_ABOVE_ROOT,
    };
    for (k, m) in tier_mount_candidates.iter().rev().enumerate() {
        let stem = split_stem_ext_lower(&m.install_path)
            .map(|(s, _)| s)
            .unwrap_or_else(|| base_name(&m.install_path).to_string());
        let (alias_key, alias) =
            make_mount_alias(tier, m.steam_id, m.uid_hash, m.is_archive, &stem);
        let priority = base_prio.saturating_add(k as u32);
        plan.mount_specs.insert(
            m.uid_hash,
            MountSpec {
                uid: m.uid.clone(),
                uid_hash: m.uid_hash,
                steam_id: m.steam_id,
                tier,
                priority,
                alias,
                alias_key,
                is_archive: m.is_archive,
                archive_restype: m.archive_restype,
                disk_path: m.install_path.clone(),
            },
        );
        match tier {
            ModTier::Override => {
                plan.mount_order_ids.push(m.uid_hash);
                plan.override_mount_order.push(m.uid_hash);
            }
            ModTier::Development => {
                plan.dev_mount_order.push(m.uid_hash);
            }
        }
    }

    populate_bucket_files(&mut tier_index, &tier_bucket_meta);
    match tier {
        ModTier::Override => plan.override_index = tier_index,
        ModTier::Development => plan.dev_index = tier_index,
    }
}

/// Build the unified dual-tier mount plan (`Override` + `Development`), virtual index, conflicts, and dependency report.
pub fn build_mods_plan(
    scanned: &[ScannedPackage],
    cfg: &ModManagerConfig,
    override_priority_mode: PriorityMode,
    dev_priority_mode: PriorityMode,
    local_override_files: &BTreeSet<String>,
    local_dev_files: &BTreeSet<String>,
) -> WorkshopPlan {
    let default_prof = ModProfile::default();
    let prof = cfg.active_profile_ref().unwrap_or(&default_prof);

    let all_dep_universe: Vec<crate::services::mod_manifest::DepNode> = scanned
        .iter()
        .map(|p| {
            let (title, _) = resolve_pkg_title(p, cfg);
            to_dep_node(p, &title)
        })
        .collect();

    let mut all_active_deps: Vec<crate::services::mod_manifest::DepNode> = Vec::with_capacity(scanned.len());
    let mut ovr_pkgs = Vec::new();
    let mut dev_pkgs = Vec::new();
    for (p, dep) in scanned.iter().zip(all_dep_universe.iter()) {
        match p.tier {
            ModTier::Override => {
                if !p.source_kind.is_orphan() && !prof.override_disabled.contains(&p.uid) {
                    all_active_deps.push(dep.clone());
                }
                ovr_pkgs.push(p);
            }
            ModTier::Development => {
                if !prof.dev_master_off
                    && !p.source_kind.is_orphan()
                    && !prof.dev_disabled.contains(&p.uid)
                {
                    all_active_deps.push(dep.clone());
                }
                dev_pkgs.push(p);
            }
        }
    }

    let mut plan = WorkshopPlan {
        file_pin_count: prof.file_pins.len() as u32,
        dev_master_off: prof.dev_master_off,
        ..Default::default()
    };
    let mut incomp_seen: BTreeSet<(String, String)> = BTreeSet::new();

    plan_one_tier(
        ModTier::Override,
        &ovr_pkgs,
        &prof.override_order,
        &prof.override_disabled,
        override_priority_mode,
        local_override_files,
        false,
        cfg,
        &all_active_deps,
        &all_dep_universe,
        &mut incomp_seen,
        &mut plan,
    );

    plan_one_tier(
        ModTier::Development,
        &dev_pkgs,
        &prof.dev_order,
        &prof.dev_disabled,
        dev_priority_mode,
        local_dev_files,
        prof.dev_master_off,
        cfg,
        &all_active_deps,
        &all_dep_universe,
        &mut incomp_seen,
        &mut plan,
    );

    plan.index = WorkshopIndex::merge_committed(&plan.override_index, &plan.dev_index);
    plan
}

/// Summary of Override-tier resources shadowed by an active Development-tier package.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrossTierDevShadow {
    pub dev_uid: String,
    pub dev_title: String,
    pub shadowed_files: u32,
}

/// Counts mounted Override-tier resource filenames shadowed by each active Development-tier
/// package (Dev 70M+ always outranks Override 11M–13M and server NWSync/HAKs).
pub fn cross_tier_dev_shadows(
    plan: &WorkshopPlan,
    scanned: &[ScannedPackage],
    local_override_files: &BTreeSet<String>,
) -> Vec<CrossTierDevShadow> {
    if plan.dev_master_off || plan.dev_mount_order.is_empty() {
        return Vec::new();
    }
    let mut pkg_by_hash: BTreeMap<u64, &ScannedPackage> = BTreeMap::new();
    for p in scanned {
        pkg_by_hash.insert(p.uid_hash, p);
    }
    let mut ovr_keys: BTreeSet<String> = BTreeSet::new();
    for fname in local_override_files {
        if !plan.override_index.is_local_override_excluded(fname) {
            ovr_keys.insert(fname.to_ascii_lowercase());
        }
    }
    for uid_hash in &plan.override_mount_order {
        let Some(pkg) = pkg_by_hash.get(uid_hash) else {
            continue;
        };
        if pkg.is_archive {
            for f in &pkg.files {
                let key = format!("{}.{}", f.stem_lower, f.ext_lower);
                if !plan.override_index.is_archive_file_excluded(*uid_hash, &key) {
                    ovr_keys.insert(key);
                }
            }
        } else if let Some(files) = plan.override_index.override_files_by_mod.get(uid_hash) {
            for f in files {
                ovr_keys.insert(f.lower_name.clone());
            }
        }
    }
    if ovr_keys.is_empty() {
        return Vec::new();
    }

    let mut out = Vec::new();
    for m in &plan.mods {
        if m.tier != ModTier::Development || !m.mounted || m.source_kind.is_separator() {
            continue;
        }
        let Some(pkg) = pkg_by_hash.get(&m.id) else {
            continue;
        };
        let mut dev_keys: BTreeSet<String> = BTreeSet::new();
        if pkg.is_archive {
            for f in &pkg.files {
                let key = format!("{}.{}", f.stem_lower, f.ext_lower);
                if !plan.dev_index.is_archive_file_excluded(m.id, &key) {
                    dev_keys.insert(key);
                }
            }
        } else if let Some(files) = plan.dev_index.override_files_by_mod.get(&m.id) {
            for f in files {
                dev_keys.insert(f.lower_name.clone());
            }
        }
        let shadowed = dev_keys.iter().filter(|k| ovr_keys.contains(*k)).count() as u32;
        if shadowed > 0 {
            out.push(CrossTierDevShadow {
                dev_uid: m.uid.clone(),
                dev_title: m.display_title.clone(),
                shadowed_files: shadowed,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_modern_and_legacy_libraryfolders_vdf() {
        let modern = b"\xEF\xBB\xBF// Valve libraryfolders\r\n\
\"libraryfolders\"\r\n\
{\r\n\
\t\"0\"\r\n\
\t{\r\n\
\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\r\n\
\t\t\"apps\"\r\n\
\t\t{\r\n\
\t\t\t\"704450\"\t\t\"12345\"\r\n\
\t\t}\r\n\
\t}\r\n\
\t\"1\"\r\n\
\t{\r\n\
\t\t\"path\"\t\t\"/srv/sd/SteamLibrary\"\r\n\
\t}\r\n\
}\r\n";
        let libs = parse_library_folders(modern);
        assert_eq!(libs.len(), 2);
        assert_eq!(libs[0].path, "C:\\Program Files (x86)\\Steam");
        assert!(libs[0].has_nwn);
        assert_eq!(libs[1].path, "/srv/sd/SteamLibrary");
        assert!(!libs[1].has_nwn);

        let legacy = br#"
"LibraryFolders"
{
    "TimeNextStatsReport" "1700000000"
    "1" "D:\\SteamLibrary"
}
"#;
        let leg = parse_library_folders(legacy);
        assert_eq!(leg.len(), 1);
        assert_eq!(leg[0].path, "D:\\SteamLibrary");
        assert!(!leg[0].has_nwn);
    }

    #[test]
    fn parses_appworkshop_acf_installed_and_details() {
        let acf = br#"
"AppWorkshop"
{
    "appid" "704450"
    "WorkshopItemsInstalled"
    {
        "123456"
        {
            "size" "987654"
            "timeupdated" "1700000100"
            "manifest" "55555"
        }
    }
    "WorkshopItemDetails"
    {
        "123456"
        {
            "timeupdated" "1700000200"
            "timetouched" "1700000300"
            "flags" "4"
        }
    }
}
"#;
        let parsed = parse_appworkshop_acf(acf);
        assert!(parsed.has_installed_section);
        assert_eq!(parsed.installed.len(), 1);
        let item = parsed.installed.get(&123456).unwrap();
        assert_eq!(item.size, 987654);
        assert_eq!(item.time_updated, 1700000100);
        assert_eq!(item.manifest, "55555");
        assert_eq!(parsed.details.get(&123456).unwrap().flags, 4);
    }

    #[test]
    fn rejects_overdeep_or_unbalanced_vdf_safely() {
        let mut deep = Vec::new();
        for i in 0..40 {
            deep.extend_from_slice(format!("\"k{i}\" {{\n").as_bytes());
        }
        for _ in 0..40 {
            deep.extend_from_slice(b"}\n");
        }
        assert!(parse_vdf(&deep).is_none());
        assert!(parse_vdf(b"\"a\" { \"b\" \"c\"").is_none());
    }

    #[test]
    fn derives_cross_platform_candidates_with_dedup_and_custom_expansion() {
        let env = SteamEnv {
            is_windows: false,
            custom_path: String::from("/custom/steamapps"),
            exe_dir: String::from("/srv/games/SteamLibrary/steamapps/common/Neverwinter Nights/bin/linux-x86"),
            home: String::from("/var/users/alice"),
            xdg_data_home: String::from("/var/users/alice/.local/share"),
            program_files_x86: String::new(),
            program_files: String::new(),
            registry_steam_paths: Vec::new(),
        };
        let libs = vec![
            SteamLibrary {
                path: String::from("/srv/games/SteamLibrary"),
                has_nwn: true,
            },
            SteamLibrary {
                path: String::from("/var/users/alice/.local/share/Steam"),
                has_nwn: false,
            },
        ];
        let cands = derive_workshop_candidates(&env, &libs);
        assert_eq!(cands[0].content_dir, "/custom/steamapps/workshop/content/704450");
        assert_eq!(cands[0].acf_path, "/custom/steamapps/workshop/appworkshop_704450.acf");
        assert_eq!(
            cands[1].content_dir,
            "/srv/games/SteamLibrary/steamapps/workshop/content/704450"
        );
        // Duplicate library entry already covered by exe-relative should not appear twice.
        let count_games = cands
            .iter()
            .filter(|c| c.content_dir == "/srv/games/SteamLibrary/steamapps/workshop/content/704450")
            .count();
        assert_eq!(count_games, 1);
        // Flatpak + Snap roots are included cleanly.
        assert!(cands.iter().any(|c| c.content_dir.contains(".var/app/com.valvesoftware.Steam")));
        assert!(cands.iter().any(|c| c.content_dir.contains("snap/steam/common")));

        // Windows drive & registry normalization
        let win_env = SteamEnv {
            is_windows: true,
            custom_path: String::new(),
            exe_dir: String::from("D:\\SteamLibrary\\steamapps\\common\\Neverwinter Nights\\bin\\win32"),
            registry_steam_paths: vec![String::from("C:/Program Files (x86)/Steam")],
            program_files_x86: String::from("C:\\Program Files (x86)"),
            program_files: String::from("C:\\Program Files"),
            ..SteamEnv::default()
        };
        let win_cands = derive_workshop_candidates(&win_env, &[]);
        assert_eq!(
            win_cands[0].content_dir,
            "D:\\SteamLibrary\\steamapps\\workshop\\content\\704450"
        );
        assert!(
            win_cands
                .iter()
                .filter(|c| dedup_key(&c.content_dir, true).contains("c:/program files (x86)/steam/"))
                .count()
                == 1
        );
    }

    #[test]
    fn non_steam_session_skips_auto_discovery_unless_custom_path_is_set() {
        let gog_env = SteamEnv {
            is_windows: true,
            custom_path: String::new(),
            exe_dir: String::from("B:\\GOG Galaxy\\Games\\Neverwinter Nights Enhanced Edition\\bin\\win32"),
            registry_steam_paths: vec![String::from("C:\\Program Files (x86)\\Steam")],
            program_files_x86: String::from("C:\\Program Files (x86)"),
            program_files: String::from("C:\\Program Files"),
            ..SteamEnv::default()
        };
        let libs = vec![SteamLibrary {
            path: String::from("D:\\SteamLibrary"),
            has_nwn: true,
        }];

        // Non-Steam session with no explicit workshop.path must not discover Steam Workshop roots.
        assert!(!is_steam_exe_dir(&gog_env.exe_dir));
        assert!(is_steam_exe_dir(
            "/srv/games/SteamLibrary/steamapps/common/Neverwinter Nights/bin/linux-x86"
        ));
        assert!(is_steam_exe_dir(
            "D:\\SteamLibrary\\steamapps\\common\\Neverwinter Nights\\bin\\win32"
        ));
        assert!(derive_workshop_candidates_for_session(&gog_env, &libs, false).is_empty());

        // Steam-connected session discovers normally.
        let steam_cands = derive_workshop_candidates_for_session(&gog_env, &libs, true);
        assert!(steam_cands.iter().any(|c| c.source_label == "library-704450"));

        // Non-Steam session with an explicit workshop.path only returns custom (priority 0) roots.
        let mut custom_env = gog_env;
        custom_env.custom_path = String::from("E:\\MyWorkshop\\704450");
        let custom_cands = derive_workshop_candidates_for_session(&custom_env, &libs, false);
        assert!(!custom_cands.is_empty());
        assert!(custom_cands.iter().all(|c| c.priority == 0));
        assert!(!custom_cands.iter().any(|c| c.content_dir.contains("SteamLibrary")));
    }

    #[test]
    fn builds_plan_fixes_case_recursion_orphans_conflicts_and_mount_order() {
        let mut cfg = WorkshopUserConfig::default();
        cfg.order = vec![200, 100];
        cfg.disabled.insert(300);
        cfg.titles.insert(100, String::from("Mod One Hundred"));
        cfg.titles.insert(200, String::from("Mod Two Hundred"));

        let mod_a = ScannedMod {
            id: 100,
            install_path: String::from("/ws/100"),
            acf_present_for_root: true,
            acf_installed: Some(InstalledAcfEntry {
                size: 5000,
                time_updated: 10,
                manifest: String::from("1"),
            }),
            acf_time_updated: 10,
            hint_title: String::new(),
            local_description: String::new(),
            local_tags: String::new(),
            misplaced_root_files: 0,
            files: vec![
                // Uppercase filename repaired + shadowed in overlap with mod 200
                ScannedFile {
                    bucket: AliasBucket::Override,
                    rel_depth: 0,
                    stem_lower: String::from("shared"),
                    ext_lower: String::from("tga"),
                    exact_disk_path: String::from("/ws/100/override/Shared.TGA"),
                    had_uppercase: true,
                    had_nested_subdir: false,
                    size_bytes: 100,
                },
                // Nested deeper vs shallower inside SAME mod -> shallow wins!
                ScannedFile {
                    bucket: AliasBucket::Override,
                    rel_depth: 2,
                    stem_lower: String::from("a"),
                    ext_lower: String::from("2da"),
                    exact_disk_path: String::from("/ws/100/override/sub/deep/a.2da"),
                    had_uppercase: false,
                    had_nested_subdir: true,
                    size_bytes: 50,
                },
                ScannedFile {
                    bucket: AliasBucket::Override,
                    rel_depth: 1,
                    stem_lower: String::from("a"),
                    ext_lower: String::from("2da"),
                    exact_disk_path: String::from("/ws/100/override/sub/a.2da"),
                    had_uppercase: false,
                    had_nested_subdir: true,
                    size_bytes: 50,
                },
                // Vanilla shader flagged cleanly
                ScannedFile {
                    bucket: AliasBucket::Override,
                    rel_depth: 0,
                    stem_lower: String::from("vs_lit"),
                    ext_lower: String::from("shd"),
                    exact_disk_path: String::from("/ws/100/override/vs_lit.shd"),
                    had_uppercase: false,
                    had_nested_subdir: false,
                    size_bytes: 20,
                },
            ],
        };

        let mod_b = ScannedMod {
            id: 200,
            install_path: String::from("/ws/200"),
            acf_present_for_root: true,
            acf_installed: Some(InstalledAcfEntry {
                size: 8000,
                time_updated: 20,
                manifest: String::from("2"),
            }),
            acf_time_updated: 20,
            hint_title: String::new(),
            local_description: String::new(),
            local_tags: String::new(),
            misplaced_root_files: 1,
            files: vec![
                ScannedFile {
                    bucket: AliasBucket::Override,
                    rel_depth: 0,
                    stem_lower: String::from("shared"),
                    ext_lower: String::from("tga"),
                    exact_disk_path: String::from("/ws/200/override/shared.tga"),
                    had_uppercase: false,
                    had_nested_subdir: false,
                    size_bytes: 200,
                },
                ScannedFile {
                    bucket: AliasBucket::Portraits,
                    rel_depth: 0,
                    stem_lower: String::from("hero_l"),
                    ext_lower: String::from("tga"),
                    exact_disk_path: String::from("/ws/200/portraits/Hero_L.TGA"),
                    had_uppercase: true,
                    had_nested_subdir: false,
                    size_bytes: 300,
                },
            ],
        };

        // Disabled mod 300 and Orphan mod 400 (ACF present for root, absent from installed)
        let mod_disabled = ScannedMod {
            id: 300,
            install_path: String::from("/ws/300"),
            acf_present_for_root: true,
            acf_installed: Some(InstalledAcfEntry::default()),
            acf_time_updated: 0,
            hint_title: String::new(),
            local_description: String::new(),
            local_tags: String::new(),
            misplaced_root_files: 0,
            files: vec![ScannedFile {
                bucket: AliasBucket::Override,
                rel_depth: 0,
                stem_lower: String::from("shared"),
                ext_lower: String::from("tga"),
                exact_disk_path: String::from("/ws/300/override/shared.tga"),
                had_uppercase: false,
                had_nested_subdir: false,
                size_bytes: 10,
            }],
        };

        let mod_orphan = ScannedMod {
            id: 400,
            install_path: String::from("/ws/400"),
            acf_present_for_root: true,
            acf_installed: None,
            acf_time_updated: 0,
            hint_title: String::new(),
            local_description: String::new(),
            local_tags: String::new(),
            misplaced_root_files: 0,
            files: vec![],
        };

        let mut local_override = BTreeSet::new();
        local_override.insert(String::from("vs_lit.shd"));

        let plan = build_workshop_plan(
            &[mod_a, mod_b, mod_disabled, mod_orphan],
            &cfg,
            PriorityMode::BelowOverride,
            &local_override,
        );

        // Visible order: configured [200, 100], then rest [300, 400]
        assert_eq!(plan.visible_order, vec![200, 100, 300, 400]);
        // Mount order is LOWEST to HIGHEST priority so 200 gets higher priority number
        assert_eq!(plan.mount_order_ids, vec![100, 200]);

        // Shallow wins inside mod 100
        assert_eq!(
            plan.index.lookup_mod_override(100, "a", "2da"),
            Some("/ws/100/override/sub/a.2da")
        );
        // Portraits bucket populated
        assert_eq!(
            plan.index.lookup_bucket(AliasBucket::Portraits, "hero_l", "tga"),
            Some("/ws/200/portraits/Hero_L.TGA")
        );

        // Conflicts: shared.tga (200 wins over 100) and vs_lit.shd (local override wins over 100)
        assert_eq!(plan.conflicts.len(), 2);
        let c_shared = plan
            .conflicts
            .iter()
            .find(|c| c.filename == "shared.tga")
            .unwrap();
        assert!(!c_shared.winner_is_local);
        assert_eq!(c_shared.winner_id, 200);
        assert_eq!(c_shared.shadowed_ids, vec![100]);

        let c_shd = plan
            .conflicts
            .iter()
            .find(|c| c.filename == "vs_lit.shd")
            .unwrap();
        assert!(c_shd.winner_is_local);
        assert_eq!(c_shd.shadowed_ids, vec![100]);

        // Disabled and Orphan do not mount
        assert!(!plan.mods[2].enabled);
        assert!(!plan.mods[3].enabled);
        assert_eq!(plan.mods[3].source, ModSource::OrphanOnDisk);
        assert_eq!(plan.mods[1].vanilla_shd_count, 1);
        assert_eq!(plan.mods[1].uppercase_repaired, 1);
        assert_eq!(plan.mods[1].nested_repaired, 2);
        assert_eq!(plan.mods[0].misplaced_root_files, 1);

        // AboveOverride flips local conflict winner to Workshop mod 100
        let plan_above = build_workshop_plan(
            &[ScannedMod {
                id: 100,
                install_path: String::from("/ws/100"),
                acf_present_for_root: false,
                acf_installed: None,
                acf_time_updated: 0,
                hint_title: String::new(),
                local_description: String::new(),
                local_tags: String::new(),
                misplaced_root_files: 0,
                files: vec![ScannedFile {
                    bucket: AliasBucket::Override,
                    rel_depth: 0,
                    stem_lower: String::from("vs_lit"),
                    ext_lower: String::from("shd"),
                    exact_disk_path: String::from("/ws/100/override/vs_lit.shd"),
                    had_uppercase: false,
                    had_nested_subdir: false,
                    size_bytes: 20,
                }],
            }],
            &cfg,
            PriorityMode::AboveOverride,
            &local_override,
        );
        assert!(!plan_above.conflicts[0].winner_is_local);
        assert_eq!(plan_above.conflicts[0].winner_id, 100);
    }

    #[test]
    fn workshop_cfg_round_trips_and_mutates() {
        let mut cfg = WorkshopUserConfig::default();
        cfg.order = vec![111, 222, 333];
        cfg.disabled.insert(222);
        cfg.titles.insert(111, String::from("Custom HD Textures"));
        cfg.titles.insert(999, String::from("Unmounted Preserved"));
        cfg.steam_titles.insert(111, String::from("Steam Title One"));
        cfg.steam_titles.insert(222, String::from("Steam Title Two"));
        cfg.steam_descs.insert(111, String::from("Line one\nLine two\\slash"));
        cfg.steam_tags.insert(111, String::from("override, textures"));

        let text = format_workshop_cfg(&cfg);
        let reparsed = parse_workshop_cfg(&text);
        assert_eq!(reparsed, cfg);

        // Backward compatibility with legacy cfg without [steam_*] sections
        let legacy_parsed = parse_workshop_cfg(b"[order]\n10\n[disabled]\n20\n[titles]\n10 = Old Name\n");
        assert_eq!(legacy_parsed.order, vec![10]);
        assert!(legacy_parsed.disabled.contains(&20));
        assert_eq!(legacy_parsed.titles.get(&10).map(|s| s.as_str()), Some("Old Name"));

        let mut moved = reparsed;
        assert!(move_mod(&mut moved, 333, -2, &[111, 222, 333]));
        assert_eq!(moved.order, vec![333, 111, 222]);
        assert!(toggle_mod(&mut moved, 222, true));
        assert!(moved.disabled.is_empty());
        // Clearing custom title removes override so Steam title takes over again
        assert!(set_title(&mut moved, 111, "  "));
        assert!(!set_title(&mut moved, 111, ""));
        assert!(!moved.titles.contains_key(&111));
        assert_eq!(moved.steam_titles.get(&111).map(|s| s.as_str()), Some("Steam Title One"));
        // Preserves cached title for unmounted ID 999 across roundtrip
        assert_eq!(moved.titles.get(&999).map(|s| s.as_str()), Some("Unmounted Preserved"));
    }

    #[test]
    fn root_misplaced_filter_ignores_steam_thumbnails_and_docs() {
        for benign in [
            "thumbnail.jpg",
            "thumbnail.JPG",
            "thumbnail.png",
            "Image 1.jpg",
            "Potions 2.png",
            "preview.bmp",
            "description.txt",
            "tags.txt",
            "tags.txt.txt",
            "Install Instructions.pdf",
            "readme.html",
            "style.css",
            "workshop.json",
        ] {
            assert!(!is_misplaced_root_nwn_file(benign), "{benign} should not warn");
        }
        for nwn in ["Gui_Panel.TGA", "vs_lit.shd", "nw_s0_fireball.ncs", "spells.2da", "cep.hak", "mod.mod"] {
            assert!(is_misplaced_root_nwn_file(nwn), "{nwn} should warn when misplaced in root");
        }
    }

    #[test]
    fn builds_steam_form_and_parses_details_json_and_bbcode() {
        assert_eq!(
            build_steam_details_form_body(&[1335795863, 1463124598]),
            "itemcount=2&publishedfileids[0]=1335795863&publishedfileids[1]=1463124598"
        );

        let cleaned = clean_steam_description(
            "[h1]Verdant [v1.4][/h1][p]First paragraph\r\n[list][*]Tree [b]one[/b][*]Water[/list][/p][hr][/hr][url=https://example.invalid]Link[/url]",
            120,
        );
        assert!(cleaned.contains("Verdant [v1.4]"));
        assert!(cleaned.contains("- Tree one"));
        assert!(cleaned.contains("- Water"));
        assert!(!cleaned.contains("[h1]"));
        assert!(!cleaned.contains("[/b]"));

        let trunc = clean_steam_description("abcdefghij", 6);
        assert_eq!(trunc, "abc...");

        // A hostile body of unclosed '[' stays linear: the raw text is cut first and each tag scan is bounded.
        let hostile = "[".repeat(4 * 1024 * 1024);
        let cleaned_hostile = clean_steam_description(&hostile, MAX_DESC_BYTES);
        assert!(cleaned_hostile.len() <= MAX_DESC_BYTES);
        // A tag whose ']' sits past the scan window is left as text; one inside it is still stripped.
        let far = format!("[{}]x", "a".repeat(MAX_BBCODE_TAG_BYTES + 1));
        assert!(clean_steam_description(&far, 1200).starts_with('['));
        assert_eq!(clean_steam_description("[b]bold[/b] \u{00e9}[i]x[/i]", 120), "bold \u{00e9}x");

        let json = br#"{
          "response": {
            "result": 1,
            "resultcount": 3,
            "publishedfiledetails": [
              {
                "publishedfileid": "1335795863",
                "result": 1,
                "title": "Verdant \u2014 \"Wilderness\"\nPack \uD83C\uDF32",
                "description": "[b]Hello[/b] world\r\n[*]Line 2",
                "time_updated": 1544839734,
                "tags": [{"tag": "override"}, {"tag": "Override"}, {"tag": "hd"}]
              },
              {
                "publishedfileid": "999999",
                "result": 9
              },
              {
                "publishedfileid": "0",
                "result": 1,
                "title": "Invalid Zero"
              }
            ]
          }
        }"#;
        let parsed = parse_steam_details_json(json);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].id, 1335795863);
        assert_eq!(parsed[0].title, "Verdant \u{2014} \"Wilderness\" Pack \u{1F332}");
        assert_eq!(parsed[0].description, "Hello world\n- Line 2");
        assert_eq!(parsed[0].tags, "override, hd");
        assert_eq!(parsed[0].time_updated, 1544839734);

        // Truncated or malformed JSON never panics and yields empty
        assert!(parse_steam_details_json(br#"{"response":{"publishedfiledetails":[{"#).is_empty());
        assert!(parse_steam_details_json(b"not json").is_empty());
    }

    #[test]
    fn rimworld_mutations_and_title_precedence_work() {
        let mut cfg = WorkshopUserConfig::default();
        cfg.disabled.insert(30);
        cfg.order = vec![10, 20, 30];

        // Activate disabled mod 30 at slot 1 between 10 and 20
        assert!(activate_mod_at(&mut cfg, 30, 1, &[10, 20]));
        assert!(!cfg.disabled.contains(&30));
        assert_eq!(cfg.order, vec![10, 30, 20]);

        // Reorder active mod 10 to slot 2 (end)
        assert!(activate_mod_at(&mut cfg, 10, 2, &[10, 30, 20]));
        assert_eq!(cfg.order, vec![30, 20, 10]);

        // Out-of-bounds slot clamps cleanly
        assert!(activate_mod_at(&mut cfg, 10, 999, &[30, 20, 10]) == false);
        assert!(activate_mod_at(&mut cfg, 30, 999, &[30, 20, 10]));
        assert_eq!(cfg.order, vec![20, 10, 30]);

        // Batch toggle
        assert!(set_all_enabled(&mut cfg, &[10, 20, 30], false));
        assert_eq!(cfg.disabled.len(), 3);
        assert!(!set_all_enabled(&mut cfg, &[10, 20, 30], false));
        assert!(set_all_enabled(&mut cfg, &[10, 30], true));
        assert_eq!(cfg.disabled.iter().copied().collect::<Vec<_>>(), vec![20]);

        // Title precedence: Custom > Steam > LocalHint > Fallback
        let meta = SteamItemMeta {
            id: 10,
            title: String::from("Steam Name"),
            description: String::from("Steam Description"),
            tags: String::from("portraits"),
            time_updated: 1,
        };
        assert!(set_steam_meta(&mut cfg, &meta));
        cfg.titles.insert(10, String::from("Custom Override"));

        let scanned = vec![
            ScannedMod {
                id: 10,
                install_path: String::from("/ws/10"),
                acf_present_for_root: false,
                acf_installed: None,
                acf_time_updated: 0,
                hint_title: String::from("HintTen"),
                local_description: String::from("Local Desc"),
                local_tags: String::from("override"),
                files: vec![],
                misplaced_root_files: 0,
            },
            ScannedMod {
                id: 20,
                install_path: String::from("/ws/20"),
                acf_present_for_root: false,
                acf_installed: None,
                acf_time_updated: 0,
                hint_title: String::from("HintTwenty"),
                local_description: String::from("Local 20"),
                local_tags: String::from("hak"),
                files: vec![],
                misplaced_root_files: 0,
            },
            ScannedMod {
                id: 30,
                install_path: String::from("/ws/30"),
                acf_present_for_root: false,
                acf_installed: None,
                acf_time_updated: 0,
                hint_title: String::new(),
                local_description: String::new(),
                local_tags: String::new(),
                files: vec![],
                misplaced_root_files: 0,
            },
        ];
        cfg.steam_titles.insert(30, String::from("Steam Thirty"));
        let local = BTreeSet::new();
        let plan = build_workshop_plan(&scanned, &cfg, PriorityMode::BelowOverride, &local);
        let m10 = plan.mods.iter().find(|m| m.id == 10).unwrap();
        let m20 = plan.mods.iter().find(|m| m.id == 20).unwrap();
        let m30 = plan.mods.iter().find(|m| m.id == 30).unwrap();
        assert_eq!(m10.display_title, "Custom Override");
        assert_eq!(m10.title_source, TitleSource::Custom);
        assert_eq!(m10.description, "Steam Description");
        assert_eq!(m20.display_title, "HintTwenty");
        assert_eq!(m20.title_source, TitleSource::LocalHint);
        assert_eq!(m20.description, "Local 20");
        assert_eq!(m30.display_title, "Steam Thirty");
        assert_eq!(m30.title_source, TitleSource::Steam);
    }

    #[test]
    fn dual_tier_archives_2da_profiles_and_migration() {
        let mut legacy = WorkshopUserConfig::default();
        legacy.order = vec![100, 200];
        legacy.disabled.insert(200);
        legacy.titles.insert(100, String::from("Legacy Custom"));
        legacy.steam_titles.insert(200, String::from("Steam Two"));

        let mut cfg = migrate_legacy_workshop_cfg(&legacy);
        let serialized = format_mods_cfg(&cfg);
        let reparsed = parse_mods_cfg(&serialized);
        assert_eq!(reparsed.active_profile, "default");
        let prof = reparsed.active_profile_ref().unwrap();
        assert_eq!(prof.override_order, vec!["ws:100", "ws:200"]);
        assert!(prof.override_disabled.contains("ws:200"));
        assert_eq!(reparsed.titles.get("ws:100").map(String::as_str), Some("Legacy Custom"));

        // Profile creation, clipboard export/import
        assert!(create_profile(&mut cfg, "dev-work", true).is_ok());
        assert_eq!(cfg.active_profile, "dev-work");
        assert!(set_dev_master_off(&mut cfg, true));
        let l_uid = add_linked_folder(&mut cfg, ModTier::Development, "/tmp/git-worktree", false).unwrap();
        assert!(l_uid.starts_with("link_dev:"));
        let code = export_profile_code(&cfg);
        assert!(code.starts_with("CXMODS1;"));
        let mut cfg2 = ModManagerConfig::default();
        let imported_name = import_profile_code(&mut cfg2, &code).expect("import ok");
        assert_eq!(imported_name, "dev-work");
        assert!(cfg2.active_profile_ref().unwrap().dev_master_off);
        assert!(remove_linked_folder(&mut cfg, &l_uid));

        // Dual-tier build_mods_plan with 2DA conflict + archive alias + manifest dep
        let ovr_uid = String::from("ovr:base_pack");
        let dev_uid = String::from("dev:my_wip");
        let hak_uid = String::from("dev:extra.hak");
        let ovr_pkg = ScannedPackage {
            uid: ovr_uid.clone(),
            uid_hash: mod_uid_hash(&ovr_uid),
            steam_id: 0,
            tier: ModTier::Override,
            source_kind: ModSourceKind::LocalOverrideFolder,
            is_archive: false,
            archive_restype: 0,
            archive_size_bytes: 0,
            has_manifest: true,
            manifest: Some(crate::services::mod_manifest::ModManifest {
                id: Some(String::from("base")),
                name: Some(String::from("Base Override Pack")),
                ..Default::default()
            }),
            git_branch: String::new(),
            install_path: String::from("/nwn/override/base_pack"),
            acf_present_for_root: false,
            acf_installed: None,
            acf_time_updated: 0,
            hint_title: String::new(),
            local_description: String::new(),
            local_tags: String::new(),
            files: vec![ScannedFile {
                bucket: AliasBucket::Override,
                rel_depth: 0,
                stem_lower: String::from("appearance"),
                ext_lower: String::from("2da"),
                exact_disk_path: String::from("/nwn/override/base_pack/appearance.2da"),
                had_uppercase: false,
                had_nested_subdir: false,
                size_bytes: 100,
            }],
            misplaced_root_files: 0,
            userpatch_index: None,
        };
        let dev_pkg = ScannedPackage {
            uid: dev_uid.clone(),
            uid_hash: mod_uid_hash(&dev_uid),
            steam_id: 0,
            tier: ModTier::Development,
            source_kind: ModSourceKind::DevFolder,
            is_archive: false,
            archive_restype: 0,
            archive_size_bytes: 0,
            has_manifest: true,
            manifest: Some(crate::services::mod_manifest::ModManifest {
                id: Some(String::from("wip")),
                name: Some(String::from("WIP Dev Repo")),
                requires: vec![String::from("missing_dep")],
                ..Default::default()
            }),
            git_branch: String::from("feat/trees"),
            install_path: String::from("/nwn/development/my_wip"),
            acf_present_for_root: false,
            acf_installed: None,
            acf_time_updated: 0,
            hint_title: String::new(),
            local_description: String::new(),
            local_tags: String::new(),
            files: vec![ScannedFile {
                bucket: AliasBucket::Override,
                rel_depth: 0,
                stem_lower: String::from("placeables"),
                ext_lower: String::from("2da"),
                exact_disk_path: String::from("/nwn/development/my_wip/placeables.2da"),
                had_uppercase: false,
                had_nested_subdir: false,
                size_bytes: 50,
            }],
            misplaced_root_files: 0,
            userpatch_index: None,
        };
        let dev_hak = ScannedPackage {
            uid: hak_uid.clone(),
            uid_hash: mod_uid_hash(&hak_uid),
            steam_id: 0,
            tier: ModTier::Development,
            source_kind: ModSourceKind::DevArchive,
            is_archive: true,
            archive_restype: 2061,
            archive_size_bytes: 4096,
            has_manifest: false,
            manifest: None,
            git_branch: String::new(),
            install_path: String::from("/nwn/development/extra.hak"),
            acf_present_for_root: false,
            acf_installed: None,
            acf_time_updated: 0,
            hint_title: String::from("extra.hak"),
            local_description: String::new(),
            local_tags: String::new(),
            files: vec![ScannedFile {
                bucket: AliasBucket::Override,
                rel_depth: 0,
                stem_lower: String::from("placeables"),
                ext_lower: String::from("2da"),
                exact_disk_path: String::from("/nwn/development/extra.hak"),
                had_uppercase: false,
                had_nested_subdir: false,
                size_bytes: 0,
            }],
            misplaced_root_files: 0,
            userpatch_index: None,
        };

        let mut cfg_live = ModManagerConfig::default();
        cfg_live.ensure_active_profile().dev_order = vec![hak_uid.clone(), dev_uid.clone()];
        let mut local_ovr = BTreeSet::new();
        local_ovr.insert(String::from("appearance.2da"));
        let local_dev = BTreeSet::new();

        let live_pkgs = vec![ovr_pkg, dev_pkg, dev_hak];
        let plan = build_mods_plan(
            &live_pkgs,
            &cfg_live,
            PriorityMode::BelowOverride,
            PriorityMode::AboveOverride,
            &local_ovr,
            &local_dev,
        );
        assert_eq!(plan.mods.len(), 3);
        assert_eq!(plan.two_da_conflicts, 2);
        assert_eq!(plan.dep_issues.len(), 1);
        assert_eq!(plan.dev_mount_order.len(), 2);
        assert_eq!(plan.override_mount_order.len(), 1);
        let hak_spec = plan.mount_specs.get(&mod_uid_hash(&hak_uid)).unwrap();
        assert!(hak_spec.is_archive);
        assert!(hak_spec.alias.starts_with("CXAR_"));
        assert!(hak_spec.priority >= DEV_PRIORITY_BAND_ABOVE_ROOT);
        assert_eq!(
            plan.index.lookup_archive_path(mod_uid_hash(&hak_uid), 2061),
            Some("/nwn/development/extra.hak")
        );
        assert_eq!(plan.index.lookup_archive_path(mod_uid_hash(&hak_uid), 9997), None);

        // Master Dev Off unmounts Dev without unmounting Override or marking Dev pins stale.
        assert!(set_file_pin(
            &mut cfg_live,
            ModTier::Development,
            AliasBucket::Override,
            "placeables.2da",
            &dev_uid
        ));
        set_dev_master_off(&mut cfg_live, true);
        let plan_off = build_mods_plan(
            &live_pkgs,
            &cfg_live,
            PriorityMode::BelowOverride,
            PriorityMode::AboveOverride,
            &local_ovr,
            &local_dev,
        );
        assert!(plan_off.dev_master_off);
        assert_eq!(plan_off.override_mount_order.len(), 1);
        assert!(plan_off.dev_mount_order.is_empty());
        assert_eq!(plan_off.stale_pin_count, 0);

        // Verify alias parser roundtrip
        let parsed = parse_mod_alias(&hak_spec.alias_key);
        assert_eq!(parsed, Some(ParsedModAlias::ArchiveHash(mod_uid_hash(&hak_uid))));
        assert_eq!(parse_mod_alias("CXWS_12345"), Some(ParsedModAlias::Workshop(12345)));
    }

    #[test]
    fn separators_roundtrip_order_and_never_mount_or_conflict() {
        let mut cfg = ModManagerConfig::default();
        let m1 = String::from("ovr:alpha");
        let m2 = String::from("ovr:beta");
        let s1 = add_separator(
            &mut cfg,
            ModTier::Override,
            "Textures & Meshes",
            2,
            &[m1.clone(), m2.clone()],
            Some(0),
        );
        assert!(s1.starts_with("sep_ovr:"));
        let s2 = add_separator(
            &mut cfg,
            ModTier::Override,
            "Textures & Meshes",
            7, // modulo 6 -> 1
            &[s1.clone(), m1.clone(), m2.clone()],
            Some(2),
        );
        assert_ne!(s1, s2);
        assert!(rename_separator(&mut cfg, &s1, "Visual Overhaul"));
        assert!(!rename_separator(&mut cfg, &s1, "   "));
        assert!(set_separator_collapsed(&mut cfg, &s1, true));
        assert!(set_separator_color(&mut cfg, &s1, 4));
        assert!(!toggle_mod_uid(&mut cfg, ModTier::Override, &s1, false));

        // cfg roundtrip
        let bytes = format_mods_cfg(&cfg);
        let reparsed = parse_mods_cfg(&bytes);
        let rp = reparsed.active_profile_ref().unwrap();
        assert_eq!(rp.separators.len(), 2);
        assert_eq!(rp.separators[&s1].title, "Visual Overhaul");
        assert_eq!(rp.separators[&s1].color, 4);
        assert!(rp.separators[&s1].collapsed);
        assert_eq!(rp.separators[&s2].color, 1);

        // CXMODS1 roundtrip
        let code = export_profile_code(&cfg);
        assert!(code.contains(";seps="));
        let mut cfg_imp = ModManagerConfig::default();
        let _ = import_profile_code(&mut cfg_imp, &code).expect("import seps");
        let ip = cfg_imp.active_profile_ref().unwrap();
        assert_eq!(ip.separators[&s1], rp.separators[&s1]);

        // build_mods_plan includes separators in mod list without mounting them
        let pkg1 = ScannedPackage {
            uid: m1.clone(),
            uid_hash: mod_uid_hash(&m1),
            steam_id: 0,
            tier: ModTier::Override,
            source_kind: ModSourceKind::LocalOverrideFolder,
            is_archive: false,
            archive_restype: 0,
            archive_size_bytes: 0,
            has_manifest: true,
            manifest: Some(crate::services::mod_manifest::ModManifest {
                id: Some(String::from("alpha")),
                load_before: vec![String::from("beta")],
                ..Default::default()
            }),
            git_branch: String::new(),
            install_path: String::from("/ovr/alpha"),
            acf_present_for_root: false,
            acf_installed: None,
            acf_time_updated: 0,
            hint_title: String::from("Alpha"),
            local_description: String::new(),
            local_tags: String::new(),
            files: vec![ScannedFile {
                bucket: AliasBucket::Override,
                rel_depth: 0,
                stem_lower: String::from("alpha_tex"),
                ext_lower: String::from("tga"),
                exact_disk_path: String::from("/ovr/alpha/alpha_tex.tga"),
                had_uppercase: false,
                had_nested_subdir: false,
                size_bytes: 100,
            }],
            misplaced_root_files: 0,
            userpatch_index: None,
        };
        let pkg2 = ScannedPackage {
            uid: m2.clone(),
            uid_hash: mod_uid_hash(&m2),
            steam_id: 0,
            tier: ModTier::Override,
            source_kind: ModSourceKind::LocalOverrideFolder,
            is_archive: false,
            archive_restype: 0,
            archive_size_bytes: 0,
            has_manifest: true,
            manifest: Some(crate::services::mod_manifest::ModManifest {
                id: Some(String::from("beta")),
                ..Default::default()
            }),
            git_branch: String::new(),
            install_path: String::from("/ovr/beta"),
            acf_present_for_root: false,
            acf_installed: None,
            acf_time_updated: 0,
            hint_title: String::from("Beta"),
            local_description: String::new(),
            local_tags: String::new(),
            files: vec![ScannedFile {
                bucket: AliasBucket::Override,
                rel_depth: 0,
                stem_lower: String::from("beta_tex"),
                ext_lower: String::from("tga"),
                exact_disk_path: String::from("/ovr/beta/beta_tex.tga"),
                had_uppercase: false,
                had_nested_subdir: false,
                size_bytes: 100,
            }],
            misplaced_root_files: 0,
            userpatch_index: None,
        };
        let empty = BTreeSet::new();
        let plan = build_mods_plan(
            &[pkg1, pkg2],
            &cfg,
            PriorityMode::BelowOverride,
            PriorityMode::BelowOverride,
            &empty,
            &empty,
        );
        assert_eq!(plan.mods.len(), 4);
        assert_eq!(plan.override_mount_order.len(), 2);
        assert!(!plan.mount_specs.contains_key(&mod_uid_hash(&s1)));
        let sep_sum = plan.mods.iter().find(|m| m.uid == s1).unwrap();
        assert!(sep_sum.source_kind.is_separator());
        assert!(sep_sum.sep_collapsed);
        assert_eq!(sep_sum.sep_color, 4);
        assert!(!sep_sum.mounted);

        // Auto-sort sorts real mods while keeping separators anchored in their slots.
        let nodes = vec![
            crate::services::mod_manifest::DepNode {
                uid: m1.clone(),
                manifest_id: Some(String::from("alpha")),
                display_name: String::from("Alpha"),
                priority: 0,
                requires: Vec::new(),
                load_after: Vec::new(),
                load_before: vec![String::from("beta")],
                incompatible: Vec::new(),
            },
            crate::services::mod_manifest::DepNode {
                uid: m2.clone(),
                manifest_id: Some(String::from("beta")),
                display_name: String::from("Beta"),
                priority: 0,
                requires: Vec::new(),
                load_after: Vec::new(),
                load_before: Vec::new(),
                incompatible: Vec::new(),
            },
        ];
        let (sorted_chg, _) = auto_sort_tier(&mut cfg, ModTier::Override, &nodes);
        assert!(sorted_chg);
        let ord = cfg.active_profile_ref().unwrap().order(ModTier::Override);
        assert_eq!(ord[0], s1);
        assert_eq!(ord[1], m2);
        assert_eq!(ord[2], s2);
        assert_eq!(ord[3], m1);

        // Reset preserves separator UIDs while clearing mod order; remove deletes completely.
        assert!(reset_tier_order(&mut cfg, ModTier::Override));
        assert_eq!(cfg.active_profile_ref().unwrap().order(ModTier::Override), &[s1.clone(), s2.clone()]);
        assert!(!reset_tier_order(&mut cfg, ModTier::Override));
        assert!(remove_separator(&mut cfg, ModTier::Override, &s1));
        assert!(!cfg.active_profile_ref().unwrap().separators.contains_key(&s1));
    }

    #[test]
    fn bucket_ext_accepts_ui_and_shader_formats_while_root_filter_ignores_thumbnails() {
        for ext in ["png", "tml", "ktx", "4pc", "bmp", "jpg", "glsl", "otf"] {
            assert!(
                is_bucket_nwn_resource_ext(ext),
                "expected bucket extension filter to accept .{ext}"
            );
        }
        assert!(!is_misplaced_root_nwn_file("preview.png"));
        assert!(!is_misplaced_root_nwn_file("thumb.jpg"));
        assert!(!is_misplaced_root_nwn_file("splash.bmp"));
        assert!(is_misplaced_root_nwn_file("nui_windowh.tga"));
    }

    fn make_test_pkg(
        uid: &str,
        tier: ModTier,
        source_kind: ModSourceKind,
        is_archive: bool,
        files: Vec<(&str, &str, AliasBucket)>,
    ) -> ScannedPackage {
        let mut sfiles = Vec::with_capacity(files.len());
        for (stem, ext, bucket) in files {
            let path = if is_archive {
                format!("/{tier_lbl}/{uid}.hak", tier_lbl = tier.as_label())
            } else {
                format!("/{uid}/{}/{stem}.{ext}", bucket.as_label())
            };
            sfiles.push(ScannedFile {
                bucket,
                rel_depth: 0,
                stem_lower: String::from(stem),
                ext_lower: String::from(ext),
                exact_disk_path: path,
                had_uppercase: false,
                had_nested_subdir: false,
                size_bytes: 128,
            });
        }
        ScannedPackage {
            uid: String::from(uid),
            uid_hash: mod_uid_hash(uid),
            steam_id: 0,
            tier,
            source_kind,
            is_archive,
            archive_restype: if is_archive { 2061 } else { 0 },
            archive_size_bytes: if is_archive { 512 } else { 0 },
            has_manifest: false,
            manifest: None,
            git_branch: String::new(),
            install_path: format!("/pkg/{uid}"),
            acf_present_for_root: false,
            acf_installed: None,
            acf_time_updated: 0,
            hint_title: String::from(uid),
            local_description: String::new(),
            local_tags: String::new(),
            files: sfiles,
            misplaced_root_files: 0,
            userpatch_index: None,
        }
    }

    #[test]
    fn file_pins_roundtrip_cfg_and_profile_code_and_resolve_plans() {
        let mut cfg = ModManagerConfig::default();
        let uid_a = "ovr:mod_a";
        let uid_b = "ovr:mod_b";
        let uid_c = "ovr:mod_c.hak";
        let uid_dev = "dev:wip_pack";
        cfg.ensure_active_profile().override_order =
            vec![String::from(uid_a), String::from(uid_b), String::from(uid_c)];

        // Mutation & persistence roundtrip (Override + Dev, mod target + "local").
        assert!(set_file_pin(&mut cfg, ModTier::Override, AliasBucket::Override, "Shared.TGA", uid_b));
        assert!(!set_file_pin(&mut cfg, ModTier::Override, AliasBucket::Override, "shared.tga", uid_b));
        assert!(set_file_pin(&mut cfg, ModTier::Override, AliasBucket::Portraits, "hero_l.tga", uid_b));
        assert!(set_file_pin(&mut cfg, ModTier::Development, AliasBucket::Override, "dev_tex.dds", LOCAL_PIN_TARGET));

        let raw = format_mods_cfg(&cfg);
        let reparsed = parse_mods_cfg(&raw);
        assert_eq!(reparsed.active_profile_ref().unwrap().file_pins.len(), 3);

        let code = export_profile_code(&cfg);
        assert!(code.contains(";pins="));
        let mut imp_cfg = ModManagerConfig::default();
        let _ = import_profile_code(&mut imp_cfg, &code).expect("import pins");
        assert_eq!(
            imp_cfg.active_profile_ref().unwrap().file_pins,
            cfg.active_profile_ref().unwrap().file_pins
        );

        // Folder + archive pin resolution: mod_b beats higher-priority mod_a, archive mod_c also checked.
        let pkgs = vec![
            make_test_pkg(
                uid_a,
                ModTier::Override,
                ModSourceKind::LocalOverrideFolder,
                false,
                vec![
                    ("shared", "tga", AliasBucket::Override),
                    ("hero_l", "tga", AliasBucket::Portraits),
                    ("local_contested", "2da", AliasBucket::Override),
                    ("arch_contested", "mdl", AliasBucket::Override),
                ],
            ),
            make_test_pkg(
                uid_b,
                ModTier::Override,
                ModSourceKind::LocalOverrideFolder,
                false,
                vec![
                    ("shared", "tga", AliasBucket::Override),
                    ("hero_l", "tga", AliasBucket::Portraits),
                    ("arch_contested", "mdl", AliasBucket::Override),
                ],
            ),
            make_test_pkg(
                uid_c,
                ModTier::Override,
                ModSourceKind::LocalModsArchive,
                true,
                vec![("arch_contested", "mdl", AliasBucket::Override)],
            ),
            make_test_pkg(
                uid_dev,
                ModTier::Development,
                ModSourceKind::DevFolder,
                false,
                vec![("dev_tex", "dds", AliasBucket::Override)],
            ),
        ];

        // Also pin arch_contested.mdl (Archive C vs Mod B, put Archive C ABOVE Mod B first via pin):
        // Reverse: let's pin arch_contested.mdl to Mod B? Notice order is [mod_a, mod_b, mod_c.hak] so mod_b beats mod_c naturally;
        // pin arch_contested.mdl to mod_c.hak to verify higher-priority mod_b is NOT excluded on archive when mod_c is below, wait:
        // mod_b IS folder above mod_c, so mod_b gets excluded and mod_c wins! And let's test an archive above another mod too.
        let _ = set_file_pin(&mut cfg, ModTier::Override, AliasBucket::Override, "arch_contested.mdl", uid_c);
        let _ = set_file_pin(&mut cfg, ModTier::Override, AliasBucket::Override, "local_contested.2da", uid_a);

        let mut local_ovr = BTreeSet::new();
        local_ovr.insert(String::from("local_contested.2da"));
        let mut local_dev = BTreeSet::new();
        local_dev.insert(String::from("dev_tex.dds"));

        // Mode BelowOverride: local override/ normally beats mod_a on local_contested.2da,
        // and local development/ normally beats wip_pack on dev_tex.dds.
        // Pinning local_contested.2da -> mod_a excludes local_override; pinning dev_tex.dds -> "local" excludes dev mod!
        let plan = build_mods_plan(
            &pkgs,
            &cfg,
            PriorityMode::BelowOverride,
            PriorityMode::AboveOverride,
            &local_ovr,
            &local_dev,
        );

        let c_shared = plan.conflicts.iter().find(|c| c.filename == "shared.tga").unwrap();
        assert_eq!(c_shared.natural_winner_uid, uid_a);
        assert_eq!(c_shared.winner_uid, uid_b);
        assert_eq!(c_shared.pinned_target, uid_b);
        assert!(!c_shared.pin_stale);
        assert_eq!(c_shared.candidate_uids, vec![uid_a, uid_b]);
        assert!(plan.index.lookup_mod_override(mod_uid_hash(uid_a), "shared", "tga").is_none());
        assert!(plan.index.lookup_mod_override(mod_uid_hash(uid_b), "shared", "tga").is_some());

        let c_port = plan.conflicts.iter().find(|c| c.filename == "hero_l.tga").unwrap();
        assert_eq!(c_port.winner_uid, uid_b);
        assert_eq!(
            plan.index.lookup_bucket(AliasBucket::Portraits, "hero_l", "tga"),
            Some("/ovr:mod_b/portraits/hero_l.tga")
        );
        assert!(plan.index.is_bucket_mod_pinned_over_local(AliasBucket::Portraits, "hero_l.tga"));

        let c_local_mod = plan.conflicts.iter().find(|c| c.filename == "local_contested.2da").unwrap();
        assert!(c_local_mod.natural_winner_is_local);
        assert_eq!(c_local_mod.winner_uid, uid_a);
        assert!(!c_local_mod.winner_is_local);
        assert!(plan.index.is_local_override_excluded("local_contested.2da"));

        let c_dev_local = plan.conflicts.iter().find(|c| c.filename == "dev_tex.dds").unwrap();
        assert!(c_dev_local.winner_is_local);
        assert_eq!(c_dev_local.pinned_target, LOCAL_PIN_TARGET);
        assert!(plan.index.lookup_mod_override(mod_uid_hash(uid_dev), "dev_tex", "dds").is_none());

        let ma = plan.mods.iter().find(|m| m.uid == uid_a).unwrap();
        let mb = plan.mods.iter().find(|m| m.uid == uid_b).unwrap();
        assert_eq!(mb.pin_wins, 2); // shared.tga + hero_l.tga
        assert_eq!(ma.pin_losses, 3); // lost shared.tga + hero_l.tga + arch_contested.mdl vs load order

        // Test archive exclusion (`archive_excluded_by_mod`) by placing archive first in order and pinning mod_b.
        cfg.ensure_active_profile().override_order = vec![String::from(uid_c), String::from(uid_b), String::from(uid_a)];
        assert!(set_file_pin(&mut cfg, ModTier::Override, AliasBucket::Override, "arch_contested.mdl", uid_b));
        // Also flip Override priority to AboveOverride and pin local_contested.2da to "local".
        assert!(set_file_pin(&mut cfg, ModTier::Override, AliasBucket::Override, "local_contested.2da", LOCAL_PIN_TARGET));
        let plan_arch = build_mods_plan(
            &pkgs,
            &cfg,
            PriorityMode::AboveOverride,
            PriorityMode::BelowOverride,
            &local_ovr,
            &local_dev,
        );
        assert!(plan_arch.index.is_archive_excluded(mod_uid_hash(uid_c)));
        assert!(plan_arch.index.is_archive_file_excluded(mod_uid_hash(uid_c), "arch_contested.mdl"));
        let c_loc_win = plan_arch.conflicts.iter().find(|c| c.filename == "local_contested.2da").unwrap();
        assert!(c_loc_win.winner_is_local);
        assert!(plan_arch.index.lookup_mod_override(mod_uid_hash(uid_a), "local_contested", "2da").is_none());

        // Disabling pinned winner mod_b marks pins referencing mod_b stale & falls back cleanly.
        assert!(toggle_mod_uid(&mut cfg, ModTier::Override, uid_b, false));
        let plan_stale = build_mods_plan(
            &pkgs,
            &cfg,
            PriorityMode::AboveOverride,
            PriorityMode::BelowOverride,
            &local_ovr,
            &local_dev,
        );
        let c_arch_stale = plan_stale.conflicts.iter().find(|c| c.filename == "arch_contested.mdl").unwrap();
        assert!(c_arch_stale.pin_stale);
        assert_eq!(c_arch_stale.winner_uid, uid_c);
        assert!(plan_stale.stale_pin_count >= 1);
        assert!(plan_stale.unmatched_pins.iter().any(|u| u.filename == "shared.tga" && !u.target_active));

        assert!(clear_file_pin(&mut cfg, ModTier::Override, AliasBucket::Override, "shared.tga"));
        let (cleared_any, had_ovr, had_dev) = clear_all_file_pins(&mut cfg);
        assert!(cleared_any && had_ovr && had_dev);
        assert!(cfg.active_profile_ref().unwrap().file_pins.is_empty());
    }

    #[test]
    fn hardens_aliases_paths_cfgs_buckets_and_cross_tier_deps() {
        // Non-ASCII alias slicing, mixed-case CXWS_, whitespace, and signed hex rejection
        assert_eq!(parse_mod_alias("aaaaé12345"), None);
        assert_eq!(parse_mod_alias("日本語test"), None);
        assert_eq!(parse_mod_alias("Cxws_42"), Some(ParsedModAlias::Workshop(42)));
        assert_eq!(parse_mod_alias("CXWS_ 42"), None);
        assert_eq!(parse_mod_alias("CXMP_+1"), None);

        // Windows UNC traversal containment, dedup_key, POSIX backslash, and parent_dir roots
        assert_eq!(
            normalize_path(r"\\server\share\..\..\evil\sub", true),
            r"\\server\share\evil\sub"
        );
        assert_eq!(
            dedup_key(r"\\Server\Share\Mod\", true),
            dedup_key("//server/share/mod", true)
        );
        assert_eq!(dedup_key(r"C:\", true), "c:/");
        assert_ne!(dedup_key(r"C:\", true), dedup_key("C:", true));
        assert_eq!(normalize_path("/tmp/dir\\name/..", false), "/tmp");
        assert_eq!(parent_dir("/", false), None);
        assert_eq!(parent_dir(r"C:\", true), None);
        assert_eq!(parent_dir(r"\\server\share", true), None);
        assert_eq!(parent_dir(r"\\server\share\sub", true).as_deref(), Some(r"\\server\share\"));

        // Linked folder validation & tier-safe removal
        let mut cfg_links = ModManagerConfig::default();
        assert!(add_linked_folder(&mut cfg_links, ModTier::Override, "relative/path", false).is_err());
        assert!(add_linked_folder(&mut cfg_links, ModTier::Override, "/", false).is_err());
        assert!(add_linked_folder(&mut cfg_links, ModTier::Override, r"\\server\share", true).is_err());
        let l1 = add_linked_folder(&mut cfg_links, ModTier::Override, "/tmp/shared_mod", false).unwrap();
        let l2 = add_linked_folder(&mut cfg_links, ModTier::Development, "/var/tmp/shared_mod", false).unwrap();
        assert!(!remove_linked_folder(&mut cfg_links, "shared_mod"));
        assert!(remove_linked_folder(&mut cfg_links, &l1));
        assert!(remove_linked_folder(&mut cfg_links, "shared_mod"));
        let _ = l2;

        // Legacy BOM + backslash-r preservation + non-UTF-8 cx-mods.cfg + unknown section + titles escape
        let mut legacy_bom = b"\xEF\xBB\xBF[order]\n100\n[steam_titles]\n100 = C:\\repo\\mod\n".to_vec();
        let lcfg = parse_workshop_cfg(&legacy_bom);
        assert_eq!(lcfg.order, vec![100]);
        assert_eq!(lcfg.steam_titles.get(&100).map(String::as_str), Some("C:\\repo\\mod"));
        legacy_bom.clear();

        let mut mods_cfg_raw = b"\xEF\xBB\xBFactive_profile = main\n[future]\nactive_profile = evil\n[profile.main]\noverride_order = ovr:foo\n[titles]\novr\\nbar = Title\n".to_vec();
        mods_cfg_raw.extend_from_slice(b"ovr:latin = Caf\xe9\n");
        let parsed_mods = parse_mods_cfg(&mods_cfg_raw);
        assert_eq!(parsed_mods.active_profile, "main");
        assert!(parsed_mods.profiles["main"].override_order.contains(&String::from("ovr:foo")));
        assert_eq!(parsed_mods.titles.get("ovr\nbar").map(String::as_str), Some("Title"));

        // Separator title containing '|' and CXMODS1 line-wrap + non-clobbering import
        let mut cfg_sep = ModManagerConfig::default();
        let sep_uid = add_separator(&mut cfg_sep, ModTier::Override, "Textures | Meshes", 1, &[], Some(0));
        assert!(!sep_uid.contains('|'));
        let rep_sep = parse_mods_cfg(&format_mods_cfg(&cfg_sep));
        assert_eq!(
            rep_sep.active_profile_ref().unwrap().separators[&sep_uid].title,
            "Textures | Meshes"
        );
        let code = export_profile_code(&cfg_sep);
        let wrapped = format!("{}\n{}", &code[..12], &code[12..]);
        let mut target_cfg = ModManagerConfig::default();
        let imp_name = import_profile_code(&mut target_cfg, &wrapped).expect("wrapped CXMODS1");
        assert_eq!(imp_name, "default_2");
        assert!(target_cfg.profiles.contains_key("default"));

        // auto_sort_tier keeps separators aligned when disabled mods exist
        let mut sort_cfg = ModManagerConfig::default();
        let s_id = add_separator(&mut sort_cfg, ModTier::Override, "Header", 0, &["ovr:disabled".into(), "ovr:b".into(), "ovr:a".into()], Some(1));
        sort_cfg.ensure_active_profile().override_disabled.insert("ovr:disabled".into());
        let nodes = vec![
            crate::services::mod_manifest::DepNode { uid: "ovr:b".into(), display_name: "B".into(), load_after: vec!["ovr:a".into()], ..Default::default() },
            crate::services::mod_manifest::DepNode { uid: "ovr:a".into(), display_name: "A".into(), ..Default::default() },
        ];
        let (chg, _) = auto_sort_tier(&mut sort_cfg, ModTier::Override, &nodes);
        assert!(chg);
        let ord = sort_cfg.active_profile_ref().unwrap().order(ModTier::Override);
        assert_eq!(ord[0], s_id);

        // Multi-Dev non-Override bucket top-wins priority, deduped bucket_files, non-Override local pin, & cross-tier requires
        let mut dev_high = make_test_pkg(
            "dev:high",
            ModTier::Development,
            ModSourceKind::DevFolder,
            false,
            vec![("p1", "tga", AliasBucket::Portraits), ("p2", "tga", AliasBucket::Portraits)],
        );
        dev_high.manifest = Some(crate::services::mod_manifest::ModManifest {
            id: Some("dev_high".into()),
            requires: vec!["ovr_base".into()],
            ..Default::default()
        });
        let dev_low = make_test_pkg(
            "dev:low",
            ModTier::Development,
            ModSourceKind::DevFolder,
            false,
            vec![("p1", "tga", AliasBucket::Portraits)],
        );
        let mut ovr_base = make_test_pkg(
            "ovr:base",
            ModTier::Override,
            ModSourceKind::LocalOverrideFolder,
            false,
            vec![("p1", "tga", AliasBucket::Portraits)],
        );
        ovr_base.manifest = Some(crate::services::mod_manifest::ModManifest {
            id: Some("ovr_base".into()),
            ..Default::default()
        });
        let mut bcfg = ModManagerConfig::default();
        bcfg.ensure_active_profile().dev_order = vec!["dev:high".into(), "dev:low".into()];
        assert!(set_file_pin(&mut bcfg, ModTier::Development, AliasBucket::Portraits, "p2.tga", LOCAL_PIN_TARGET));
        let empty = BTreeSet::new();
        let bplan = build_mods_plan(
            &[ovr_base, dev_high, dev_low],
            &bcfg,
            PriorityMode::BelowOverride,
            PriorityMode::AboveOverride,
            &empty,
            &empty,
        );
        assert_eq!(
            bplan.index.lookup_bucket(AliasBucket::Portraits, "p1", "tga"),
            Some("/dev:high/portraits/p1.tga")
        );
        let portrait_files = bplan.index.bucket_files(AliasBucket::Portraits);
        assert_eq!(portrait_files.iter().filter(|f| f.lower_name == "p1.tga").count(), 1);
        assert!(!portrait_files.iter().any(|f| f.lower_name == "p2.tga"));
        assert!(bplan.index.is_bucket_local_pinned(AliasBucket::Portraits, "p2.tga"));
        assert!(bplan.dep_issues.is_empty(), "cross-tier requires should resolve: {:?}", bplan.dep_issues);
    }

    #[test]
    fn review_fixes_regression_suite() {
        assert_eq!(PRIORITY_BAND_ABOVE_OVERRIDE, 12_000_001);

        // Legacy libraryfolders.vdf skips empty keys
        let libs = parse_library_folders(br#""libraryfolders" { "" "/bad" "0" "/good" }"#);
        assert_eq!(libs.len(), 1);
        assert_eq!(libs[0].path, "/good");

        // Non-block WorkshopItemsInstalled must not set has_installed_section
        let acf = parse_appworkshop_acf(br#""AppWorkshop" { "WorkshopItemsInstalled" "not_a_block" }"#);
        assert!(!acf.has_installed_section);

        // JsonReader rejects signed hex in \u and rewinds after unpaired high surrogate
        assert_eq!(JsonReader::new(br#""\u+041""#).parse_str(), None);
        assert_eq!(JsonReader::new(br#""\uD800\u0041""#).parse_str().as_deref(), Some("\u{FFFD}A"));

        // CXMODS1 rejects empty / control-char pin targets
        let mut pcfg = ModManagerConfig::default();
        let e1 = import_profile_code(&mut pcfg, "CXMODS1;name=x;pins=0%7Coverride%7Ca.tga%7C").unwrap_err();
        assert!(e1.contains("malformed file pin"), "unexpected error: {e1}");
        let e2 = import_profile_code(&mut pcfg, "CXMODS1;name=x;pins=0%7Coverride%7Ca.tga%7Cb%0Ac").unwrap_err();
        assert!(e2.contains("malformed file pin"), "unexpected error: {e2}");

        // Wrong-tier remove_separator must not delete another tier's separator
        let mut scfg = ModManagerConfig::default();
        let ovr_sep = add_separator(&mut scfg, ModTier::Override, "Ovr", 0, &[], None);
        assert!(!remove_separator(&mut scfg, ModTier::Development, &ovr_sep));
        assert!(scfg.active_profile_ref().unwrap().separators.contains_key(&ovr_sep));
        assert!(remove_separator(&mut scfg, ModTier::Override, &ovr_sep));

        // Dev overriding an Override-pinned non-Override bucket clears Override pins;
        // single-mod non-Override mod pin under BelowOverride sets bucket_mod_pinned_over_local;
        // non-Override local pin sets local_participates == true; disabled archive keeps total_files summary.
        let ovr1 = make_test_pkg("ovr:p1", ModTier::Override, ModSourceKind::LocalOverrideFolder, false, vec![("x", "tga", AliasBucket::Portraits)]);
        let ovr2 = make_test_pkg("ovr:p2", ModTier::Override, ModSourceKind::LocalOverrideFolder, false, vec![("x", "tga", AliasBucket::Portraits), ("only", "tga", AliasBucket::Portraits)]);
        let dev1 = make_test_pkg("dev:p1", ModTier::Development, ModSourceKind::DevFolder, false, vec![("x", "tga", AliasBucket::Portraits)]);
        let mut arch_dis = make_test_pkg("ovr:arch", ModTier::Override, ModSourceKind::LocalOverrideFolder, true, vec![("a", "2da", AliasBucket::Override), ("b", "2da", AliasBucket::Override)]);
        arch_dis.install_path = "/ovr/a.hak".into();
        let mut mcfg = ModManagerConfig::default();
        mcfg.ensure_active_profile().override_order = vec!["ovr:p1".into(), "ovr:p2".into(), "ovr:arch".into()];
        mcfg.ensure_active_profile().override_disabled.insert("ovr:arch".into());
        mcfg.ensure_active_profile().dev_order = vec!["dev:p1".into()];
        assert!(set_file_pin(&mut mcfg, ModTier::Override, AliasBucket::Portraits, "x.tga", LOCAL_PIN_TARGET));
        assert!(set_file_pin(&mut mcfg, ModTier::Override, AliasBucket::Portraits, "only.tga", "ovr:p2"));
        let empty = BTreeSet::new();
        let plan = build_mods_plan(
            &[ovr1, ovr2, dev1, arch_dis],
            &mcfg,
            PriorityMode::BelowOverride,
            PriorityMode::AboveOverride,
            &empty,
            &empty,
        );
        assert_eq!(plan.index.lookup_bucket(AliasBucket::Portraits, "x", "tga"), Some("/dev:p1/portraits/x.tga"));
        assert!(!plan.index.is_bucket_local_pinned(AliasBucket::Portraits, "x.tga"));
        assert!(plan.index.is_bucket_mod_pinned_over_local(AliasBucket::Portraits, "only.tga"));
        assert!(plan.conflicts.iter().any(|c| c.bucket == AliasBucket::Portraits && c.filename == "x.tga" && c.winner_is_local && c.local_participates));
        assert!(plan.mods.iter().any(|m| m.uid == "ovr:arch" && m.summary_desc == "archive (2 entries)"));

        // Cross-tier IncompatibleActive deduplicated & Override load_after Dev rejected
        let mut om = make_test_pkg("ovr:m", ModTier::Override, ModSourceKind::LocalOverrideFolder, false, vec![("z", "nss", AliasBucket::Override)]);
        om.manifest = Some(crate::services::mod_manifest::ModManifest {
            id: Some("ovr_m".into()),
            load_after: vec!["dev_m".into()],
            incompatible: vec!["dev_m".into()],
            ..Default::default()
        });
        let mut dm = make_test_pkg("dev:m", ModTier::Development, ModSourceKind::DevFolder, false, vec![("z2", "nss", AliasBucket::Override)]);
        dm.manifest = Some(crate::services::mod_manifest::ModManifest {
            id: Some("dev_m".into()),
            incompatible: vec!["ovr_m".into()],
            ..Default::default()
        });
        let dcfg = ModManagerConfig::default();
        let dplan = build_mods_plan(&[om, dm], &dcfg, PriorityMode::BelowOverride, PriorityMode::AboveOverride, &empty, &empty);
        let incomp_cnt = dplan.dep_issues.iter().filter(|i| i.kind == crate::services::mod_manifest::DepIssueKind::IncompatibleActive).count();
        let order_cnt = dplan.dep_issues.iter().filter(|i| i.kind == crate::services::mod_manifest::DepIssueKind::OrderViolation).count();
        assert_eq!(incomp_cnt, 1, "cross-tier incompatible should emit once: {:?}", dplan.dep_issues);
        assert_eq!(order_cnt, 1, "override load_after dev should warn: {:?}", dplan.dep_issues);

        // Dev-tier package with files in development/ subfolder mounts into override_by_mod & detects conflicts;
        // Override-tier package with development/ subfolder excludes those files from total_files/buckets_mask.
        let mut dev_sub = make_test_pkg(
            "dev:sub",
            ModTier::Development,
            ModSourceKind::DevFolder,
            false,
            vec![("cx_ownlit_fs", "shd", AliasBucket::Development)],
        );
        dev_sub.files[0].exact_disk_path = "/dev:sub/development/cx_ownlit_fs.shd".into();
        let mut ovr_dev_sub = make_test_pkg(
            "ovr:ign",
            ModTier::Override,
            ModSourceKind::LocalOverrideFolder,
            false,
            vec![("ignored", "shd", AliasBucket::Development)],
        );
        ovr_dev_sub.files[0].exact_disk_path = "/ovr:ign/development/ignored.shd".into();
        let mut local_dev_set = BTreeSet::new();
        local_dev_set.insert(String::from("cx_ownlit_fs.shd"));
        let dev_sub_plan = build_mods_plan(
            &[dev_sub.clone(), ovr_dev_sub],
            &ModManagerConfig::default(),
            PriorityMode::BelowOverride,
            PriorityMode::AboveOverride,
            &empty,
            &local_dev_set,
        );
        let dev_hash = mod_uid_hash("dev:sub");
        assert_eq!(
            dev_sub_plan.index.lookup_mod_override_key(dev_hash, "cx_ownlit_fs.shd"),
            Some("/dev:sub/development/cx_ownlit_fs.shd")
        );
        assert!(!dev_sub_plan.index.is_local_dev_excluded("cx_ownlit_fs.shd"));
        assert!(!dev_sub_plan.index.bucket_entries.contains_key(&AliasBucket::Development));
        let dev_conflict = dev_sub_plan
            .conflicts
            .iter()
            .find(|c| c.tier == ModTier::Development && c.filename == "cx_ownlit_fs.shd")
            .unwrap();
        assert_eq!(dev_conflict.winner_uid, "dev:sub");
        assert!(!dev_conflict.winner_is_local);
        let ovr_sum = dev_sub_plan.mods.iter().find(|m| m.uid == "ovr:ign").unwrap();
        assert_eq!(ovr_sum.total_files, 0);
        assert_eq!(ovr_sum.buckets_mask, 0);

        let mut pin_cfg = ModManagerConfig::default();
        assert!(set_file_pin(&mut pin_cfg, ModTier::Development, AliasBucket::Override, "cx_ownlit_fs.shd", "dev:sub"));
        let pinned_dev_plan = build_mods_plan(
            &[dev_sub],
            &pin_cfg,
            PriorityMode::BelowOverride,
            PriorityMode::BelowOverride,
            &empty,
            &local_dev_set,
        );
        assert!(pinned_dev_plan.index.is_local_dev_excluded("cx_ownlit_fs.shd"));

        // slugify_folder_name trims leading/trailing spaces & Unicode C1 control chars, round-tripping pins/cfg/CXMODS1.
        assert_eq!(slugify_folder_name("[ HD Textures ]"), "hd textures");
        assert_eq!(slugify_folder_name("a\u{0085}b"), "ab");
        let space_uid = format!("ovr:{}", slugify_folder_name("[ HD Textures ]"));
        let mut scfg2 = ModManagerConfig::default();
        assert!(set_file_pin(&mut scfg2, ModTier::Override, AliasBucket::Override, "rock.tga", &space_uid));
        scfg2.ensure_active_profile().override_order = vec![space_uid.clone()];
        let saved_cfg = format_mods_cfg(&scfg2);
        let reparsed_cfg = parse_mods_cfg(&saved_cfg);
        assert_eq!(
            reparsed_cfg.active_profile_ref().unwrap().file_pins.get(&FilePinKey {
                tier: ModTier::Override,
                bucket: AliasBucket::Override,
                filename: "rock.tga".into(),
            }).map(String::as_str),
            Some(space_uid.as_str())
        );
        let exported = export_profile_code(&reparsed_cfg);
        let mut icfg = ModManagerConfig::default();
        assert!(import_profile_code(&mut icfg, &exported).is_ok());

        // add_separator caps long UTF-8 UIDs well below 256 bytes without splitting codepoints.
        let long_title: String = "\u{6F22}".repeat(100);
        let long_sep_uid = add_separator(&mut scfg2, ModTier::Override, &long_title, 1, &[], None);
        assert!(long_sep_uid.len() < 120);

        // parse_mods_cfg validates [links] paths and normalizes \\?\UNC\ paths.
        assert_eq!(normalize_path("\\\\?\\UNC\\server\\share\\sub\\..\\dir", true), "\\\\server\\share\\dir");
        assert_eq!(normalize_path("\\\\?\\C:\\games\\nwn\\..\\mods", true), "C:\\games\\mods");
        let parsed_bad_links = parse_mods_cfg(b"[links]\nlink_ovr:root = /\nlink_ovr:rel = ../foo\nlink_ovr:ok = /opt/nwn/mod1\n");
        assert_eq!(parsed_bad_links.links.len(), 1);
        assert_eq!(parsed_bad_links.links[0].path, "/opt/nwn/mod1");

        // Regression tests for path recursion, UTF-8 header boundary, separator UID validation,
        // Steam metadata caps, separator skip in set_tier_all_enabled, and committed tier index merging.
        assert_eq!(normalize_path("\\\\?\\UNC\\?\\UNC\\srv\\sh\\dir\\..", true), "\\\\?\\UNC\\srv\\sh");
        assert_eq!(normalize_path("\\\\?\\UNC\\?\\C:\\Windows", true), "\\\\?\\C:\\Windows");
        let utf8_hdr = "[\u{65E5}\u{672C}\u{8A9E}]\n[mod_caf\u{00E9}]\n[profile.\u{00E4}aaaa]\n[profile.ok]\nseparator = sep_ovr:|0|1|0|EmptySuffix\nseparator = sep_ovr:bad|pipe|0|0|0|T\nseparator = sep_ovr:ok_uid|0|1|0|Good\n".as_bytes();
        let parsed_utf8 = parse_mods_cfg(utf8_hdr);
        assert!(parsed_utf8.profiles.get("ok").is_some_and(|p| p.separators.len() == 1 && p.separators.contains_key("sep_ovr:ok_uid")));

        let long_title = "T".repeat(400);
        let mut big_tags_json = String::from("{\"response\":{\"publishedfiledetails\":[{\"publishedfileid\":\"1\",\"result\":1,\"title\":\"");
        big_tags_json.push_str(&long_title);
        big_tags_json.push_str("\",\"tags\":[");
        for idx in 0..40u32 {
            if idx > 0 {
                big_tags_json.push(',');
            }
            let tag_pad = format!("t{idx:02}_{}", "x".repeat(80));
            big_tags_json.push_str(&format!("{{\"tag\":\"{tag_pad}\"}}"));
        }
        big_tags_json.push_str("]}]}}");
        let steam_items = parse_steam_details_json(big_tags_json.as_bytes());
        assert_eq!(steam_items.len(), 1);
        assert_eq!(steam_items[0].title.len(), 256);
        assert!(steam_items[0].tags.len() <= 512);
        assert!(steam_items[0].tags.split(", ").all(|t| t.len() <= 64));

        assert!(!set_tier_all_enabled(&mut scfg2, ModTier::Override, &[String::from("sep_ovr:x")], false));
        assert_eq!(split_stem_ext_lower("  Foo.TGA  "), Some((String::from("foo"), String::from("tga"))));
        assert_eq!(split_stem_ext_lower(" .tga"), None);
        assert_eq!(split_stem_ext_lower("foo. "), None);

        let mut ovr_i = WorkshopIndex::default();
        ovr_i.bucket_entries.entry(AliasBucket::Portraits).or_default().insert(String::from("p1.tga"), (1, String::from("/ovr/p1.tga")));
        ovr_i.bucket_tiers.entry(AliasBucket::Portraits).or_default().insert(String::from("p1.tga"), ModTier::Override);
        let mut dev_i = WorkshopIndex::default();
        dev_i.bucket_entries.entry(AliasBucket::Portraits).or_default().insert(String::from("p2.tga"), (2, String::from("/dev/p2.tga")));
        dev_i.bucket_tiers.entry(AliasBucket::Portraits).or_default().insert(String::from("p2.tga"), ModTier::Development);
        let merged = WorkshopIndex::merge_committed(&ovr_i, &dev_i);
        assert_eq!(merged.bucket_tier(AliasBucket::Portraits, "p1.tga"), Some(ModTier::Override));
        assert_eq!(merged.bucket_tier(AliasBucket::Portraits, "p2.tga"), Some(ModTier::Development));
    }

    #[test]
    fn parses_userpatch_ini_and_orders_higher_patchfile_first_by_default() {
        let ini = b"\xEF\xBB\xBF; userpatch comments\r\n\
            [Other]\r\n\
            PatchFile000=ignored_other_section\r\n\
            [Patch]\r\n\
            PatchFile000=base_pack\r\n\
            PatchFile001=\"..\\hak\\mid_pack\"\r\n\
            PatchFile002=top_pack\r\n\
            PatchFile002=duplicate_ignored\r\n\
            ;PatchFile003=commented_out\r\n\
            PatchFile004=after_gap\r\n\
            [Another]\r\n\
            PatchFile003=wrong_section\r\n";
        let parsed = parse_userpatch_ini(ini);
        assert_eq!(parsed.entries.len(), 3);
        assert_eq!(parsed.entries[0], UserPatchEntry { index: 0, raw_value: String::from("base_pack") });
        assert_eq!(parsed.entries[1], UserPatchEntry { index: 1, raw_value: String::from("..\\hak\\mid_pack") });
        assert_eq!(parsed.entries[2], UserPatchEntry { index: 2, raw_value: String::from("top_pack") });
        assert_eq!(parsed.first_gap_index, Some(3));
        assert_eq!(parsed.skipped_after_gap.len(), 1);
        assert_eq!(parsed.skipped_after_gap[0].index, 4);
        assert_eq!(parsed.skipped_after_gap[0].raw_value, "after_gap");

        // Reject malformed keys (e.g. PatchFile0 without zero padding) and unsafe paths.
        let malformed = b"[Patch]\nPatchFile0=nope\nPatchFile01=nope\n";
        assert!(parse_userpatch_ini(malformed).entries.is_empty());
        assert!(is_unsafe_userpatch_value(""));
        assert!(is_unsafe_userpatch_value("\\\\server\\share\\x"));
        assert!(is_unsafe_userpatch_value("//server/share/x"));
        assert!(is_unsafe_userpatch_value("C:\\abs\\hak"));
        assert!(!is_unsafe_userpatch_value("..\\hak\\override_pack"));

        // nwn.ini [Alias] PATCH fallback parser.
        let nwn_ini = b"[Alias]\r\nHD0=.\\\r\nPATCH=.\\hak\r\n[Display Options]\r\nPATCH=nope\r\n";
        assert_eq!(parse_nwn_ini_alias(nwn_ini, "PATCH").as_deref(), Some(".\\hak"));
        assert_eq!(
            resolve_nwn_ini_alias_dir("/var/users/alice/.local/share/NWN", ".\\hak", false).as_deref(),
            Some("/var/users/alice/.local/share/NWN/hak")
        );
        assert_eq!(
            resolve_nwn_ini_alias_dir("C:\\Users\\u\\Documents\\NWN", ".\\hak", true).as_deref(),
            Some("C:\\Users\\u\\Documents\\NWN\\hak")
        );

        // Default planning order: higher PatchFileNNN wins over lower PatchFileNNN and over unordered Override mods.
        let mut p0 = make_test_pkg(
            "patch:a_base.hak",
            ModTier::Override,
            ModSourceKind::UserPatchArchive,
            true,
            vec![("shared", "dds", AliasBucket::Override)],
        );
        p0.userpatch_index = Some(0);
        let mut p1 = make_test_pkg(
            "patch:z_top.hak",
            ModTier::Override,
            ModSourceKind::UserPatchArchive,
            true,
            vec![("shared", "dds", AliasBucket::Override)],
        );
        p1.userpatch_index = Some(1);
        let ws = make_test_pkg(
            "ws:100",
            ModTier::Override,
            ModSourceKind::WorkshopAcf,
            false,
            vec![("shared", "dds", AliasBucket::Override)],
        );

        let cfg = ModManagerConfig::default();
        let empty = BTreeSet::new();
        let plan = build_mods_plan(
            &[p0.clone(), p1.clone(), ws.clone()],
            &cfg,
            PriorityMode::BelowOverride,
            PriorityMode::BelowOverride,
            &empty,
            &empty,
        );
        assert_eq!(
            plan.override_visible_uids,
            vec![
                String::from("patch:z_top.hak"),
                String::from("patch:a_base.hak"),
                String::from("ws:100"),
            ]
        );
        let spec_top = plan.mount_specs.get(&mod_uid_hash("patch:z_top.hak")).unwrap();
        let spec_base = plan.mount_specs.get(&mod_uid_hash("patch:a_base.hak")).unwrap();
        let spec_ws = plan.mount_specs.get(&mod_uid_hash("ws:100")).unwrap();
        assert!(spec_top.priority > spec_base.priority);
        assert!(spec_base.priority > spec_ws.priority);
        assert_eq!(plan.conflicts.len(), 1);
        assert_eq!(plan.conflicts[0].winner_uid, "patch:z_top.hak");
        assert_eq!(ModSourceKind::from_u8(11), ModSourceKind::UserPatchArchive);
        assert!(ModSourceKind::UserPatchArchive.is_archive());
        assert_eq!(ModSourceKind::UserPatchArchive.badge(), "PATCH");

        // Explicit user order in cx-mods.cfg overrides default userpatch.ini ordering.
        let mut cfg_custom = ModManagerConfig::default();
        cfg_custom.ensure_active_profile().override_order = vec![
            String::from("ws:100"),
            String::from("patch:a_base.hak"),
            String::from("patch:z_top.hak"),
        ];
        let plan_custom = build_mods_plan(
            &[p0, p1, ws],
            &cfg_custom,
            PriorityMode::BelowOverride,
            PriorityMode::BelowOverride,
            &empty,
            &empty,
        );
        assert_eq!(plan_custom.conflicts[0].winner_uid, "ws:100");
        assert!(
            plan_custom.mount_specs[&mod_uid_hash("ws:100")].priority
                > plan_custom.mount_specs[&mod_uid_hash("patch:a_base.hak")].priority
        );
    }

    #[test]
    fn cross_tier_dev_shadows_tracks_active_dev_and_clears_when_disabled_or_paused() {
        let ovr = make_test_pkg(
            "ws:500",
            ModTier::Override,
            ModSourceKind::WorkshopAcf,
            false,
            vec![
                ("pal_skin01", "tga", AliasBucket::Override),
                ("other_tex", "tga", AliasBucket::Override),
            ],
        );
        let dev = make_test_pkg(
            "dev:palettes",
            ModTier::Development,
            ModSourceKind::DevFolder,
            false,
            vec![
                ("pal_skin01", "tga", AliasBucket::Development),
                ("pal_hair01", "tga", AliasBucket::Development),
                ("dev_only", "tga", AliasBucket::Development),
            ],
        );
        let pkgs = vec![ovr, dev];
        let mut local_ovr = BTreeSet::new();
        local_ovr.insert(String::from("pal_hair01.tga"));
        let empty = BTreeSet::new();

        // Active Dev package shadows 1 Override-mod file + 1 local override/ file = 2.
        let mut cfg = ModManagerConfig::default();
        let plan_on = build_mods_plan(
            &pkgs,
            &cfg,
            PriorityMode::BelowOverride,
            PriorityMode::BelowOverride,
            &local_ovr,
            &empty,
        );
        let shadows = cross_tier_dev_shadows(&plan_on, &pkgs, &local_ovr);
        assert_eq!(shadows.len(), 1);
        assert_eq!(shadows[0].dev_uid, "dev:palettes");
        assert_eq!(shadows[0].shadowed_files, 2);

        // Pausing Dev tier via dev_master_off unmounts Dev and clears cross-tier shadows.
        assert!(set_dev_master_off(&mut cfg, true));
        let plan_paused = build_mods_plan(
            &pkgs,
            &cfg,
            PriorityMode::BelowOverride,
            PriorityMode::BelowOverride,
            &local_ovr,
            &empty,
        );
        assert!(plan_paused.dev_mount_order.is_empty());
        assert!(plan_paused.dev_index.override_by_mod.is_empty());
        assert!(cross_tier_dev_shadows(&plan_paused, &pkgs, &local_ovr).is_empty());

        // Resuming Dev tier but disabling the individual Dev subfolder keeps it unmounted.
        assert!(set_dev_master_off(&mut cfg, false));
        assert!(toggle_mod_uid(&mut cfg, ModTier::Development, "dev:palettes", false));
        let plan_disabled = build_mods_plan(
            &pkgs,
            &cfg,
            PriorityMode::BelowOverride,
            PriorityMode::BelowOverride,
            &local_ovr,
            &empty,
        );
        assert!(plan_disabled.dev_mount_order.is_empty());
        assert!(plan_disabled.dev_index.override_by_mod.is_empty());
        assert!(cross_tier_dev_shadows(&plan_disabled, &pkgs, &local_ovr).is_empty());
    }
}
