//! Generate the embedded dependency metadata used by **Help → About Millscale**.
//!
//! This is a build-time tool, never part of the application runtime. It consumes
//! `cargo metadata --locked --filter-platform <target>` output captured by
//! `scripts/generate-about-deps.sh`, computes the normal, non-build,
//! non-development dependency graph reachable from the `millscale` package, and
//! writes a plain Rust module of static slices. The application only parses
//! `Cargo.lock` in its build script to reject stale generated metadata; it never
//! invokes Cargo, reads manifests, or enumerates the graph at runtime.
//!
//! Workspace crates are traversed but never attributed. Third-party path
//! packages such as the vendored `wmv-decoder` are attributed because they are
//! not workspace members.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::Value;

const FORMAT_VERSION: u32 = 1;
const INTERNAL_CRATE_PREFIX: &str = "millscale";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub version: String,
    pub license: Option<String>,
    pub repository: Option<String>,
    pub homepage: Option<String>,
    pub crates_io: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Graph {
    pub target: String,
    pub root_version: String,
    pub direct: Vec<Entry>,
    pub transitive: Vec<Entry>,
}

struct Package {
    name: String,
    version: String,
    license: Option<String>,
    repository: Option<String>,
    homepage: Option<String>,
    source: Option<String>,
    manifest_path: PathBuf,
    /// Host-only proc-macro crates are build-time code: they are never linked
    /// into the application and are excluded from runtime attribution along
    /// with dependencies reachable only through them.
    proc_macro: bool,
}

struct Metadata {
    packages: BTreeMap<String, Package>,
    workspace_members: HashSet<String>,
    workspace_root: PathBuf,
    edges: BTreeMap<String, Vec<String>>,
}

fn opt_str(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

fn parse_metadata(target: &str, text: &str) -> Result<Graph, String> {
    let root: Value =
        serde_json::from_str(text).map_err(|e| format!("invalid cargo metadata JSON: {e}"))?;
    let workspace_root = PathBuf::from(
        root.get("workspace_root")
            .and_then(Value::as_str)
            .ok_or_else(|| "cargo metadata has no workspace_root".to_string())?,
    );
    let mut packages = BTreeMap::new();
    for p in root
        .get("packages")
        .and_then(Value::as_array)
        .ok_or_else(|| "cargo metadata has no packages".to_string())?
    {
        let id = p
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| "package without id".to_string())?
            .to_string();
        let manifest_path = p
            .get("manifest_path")
            .and_then(Value::as_str)
            .map(PathBuf::from)
            .ok_or_else(|| format!("package {id} has no manifest_path"))?;
        let proc_macro = p
            .get("targets")
            .and_then(Value::as_array)
            .is_some_and(|targets| {
                targets.iter().any(|t| {
                    t.get("kind")
                        .and_then(Value::as_array)
                        .is_some_and(|kinds| kinds.iter().any(|k| k.as_str() == Some("proc-macro")))
                })
            });
        packages.insert(
            id.clone(),
            Package {
                name: p
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "package without name".to_string())?
                    .to_string(),
                version: p
                    .get("version")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "package without version".to_string())?
                    .to_string(),
                license: opt_str(p, "license"),
                repository: opt_str(p, "repository"),
                homepage: opt_str(p, "homepage"),
                source: opt_str(p, "source"),
                manifest_path,
                proc_macro,
            },
        );
    }
    let workspace_members: HashSet<String> = root
        .get("workspace_members")
        .and_then(Value::as_array)
        .ok_or_else(|| "cargo metadata has no workspace_members".to_string())?
        .iter()
        .filter_map(Value::as_str)
        .map(ToOwned::to_owned)
        .collect();

    let proc_macro_ids: HashSet<String> = packages
        .iter()
        .filter(|(_, p)| p.proc_macro)
        .map(|(id, _)| id.clone())
        .collect();
    let mut edges: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for node in root
        .get("resolve")
        .and_then(|r| r.get("nodes"))
        .and_then(Value::as_array)
        .ok_or_else(|| "cargo metadata has no resolve nodes".to_string())?
    {
        let id = node
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| "resolve node without id".to_string())?
            .to_string();
        let mut deps = Vec::new();
        for dep in node
            .get("deps")
            .and_then(Value::as_array)
            .ok_or_else(|| "resolve node without deps".to_string())?
        {
            let pkg = dep
                .get("pkg")
                .and_then(Value::as_str)
                .ok_or_else(|| "dependency without pkg".to_string())?
                .to_string();
            let normal = dep
                .get("dep_kinds")
                .and_then(Value::as_array)
                .is_some_and(|kinds| {
                    kinds.iter().any(|k| {
                        matches!(k.get("kind").and_then(Value::as_str), None | Some("normal"))
                    })
                });
            // A proc-macro dependency runs on the build host and contributes no
            // runtime code. Ignoring the edge here also keeps its private
            // helper crates out unless another runtime edge reaches them.
            if normal && pkg != id && !proc_macro_ids.contains(&pkg) {
                deps.push(pkg);
            }
        }
        deps.sort();
        deps.dedup();
        edges.insert(id, deps);
    }
    let metadata = Metadata {
        packages,
        workspace_members,
        workspace_root,
        edges,
    };
    metadata.graph(target)
}

impl Metadata {
    /// True for first-party workspace crates and path crates under `crates/`.
    ///
    /// The vendored third-party `wmv-decoder` lives under `vendor/`, so it stays
    /// attributed even though its `source` is `null` like a path crate.
    fn is_internal(&self, id: &str, p: &Package) -> bool {
        if self.workspace_members.contains(id) {
            return true;
        }
        if p.source.is_some() {
            return false;
        }
        if p.name == INTERNAL_CRATE_PREFIX || p.name.starts_with("millscale-") {
            return true;
        }
        p.manifest_path
            .strip_prefix(&self.workspace_root)
            .ok()
            .and_then(Path::to_str)
            .is_some_and(|rel| rel.starts_with("crates/"))
    }

    fn entry(&self, p: &Package) -> Entry {
        Entry {
            name: p.name.clone(),
            version: p.version.clone(),
            license: p.license.clone(),
            repository: p.repository.clone(),
            homepage: p.homepage.clone(),
            crates_io: p
                .source
                .as_deref()
                .is_some_and(|s| s.starts_with("registry+") || s.starts_with("sparse+")),
        }
    }

    fn graph(self, target: &str) -> Result<Graph, String> {
        let root_id = self
            .packages
            .iter()
            .find(|(id, p)| p.name == "millscale" && self.workspace_members.contains(*id))
            .map(|(id, _)| id.clone())
            .ok_or_else(|| "cargo metadata has no workspace package named millscale".to_string())?;

        let root_version = self
            .packages
            .get(&root_id)
            .map(|p| p.version.clone())
            .unwrap_or_default();

        let mut reachable: BTreeSet<String> = BTreeSet::new();
        let mut stack = vec![root_id];
        while let Some(id) = stack.pop() {
            if !reachable.insert(id.clone()) {
                continue;
            }
            let Some(deps) = self.edges.get(&id) else {
                continue;
            };
            for dep in deps {
                if !self.packages.contains_key(dep) {
                    return Err(format!("resolve references unknown package {dep}"));
                }
                stack.push(dep.clone());
            }
        }

        let mut internal = BTreeSet::new();
        for id in &reachable {
            if let Some(p) = self.packages.get(id)
                && self.is_internal(id, p)
            {
                internal.insert(id.clone());
            }
        }

        let mut direct: BTreeMap<String, Entry> = BTreeMap::new();
        for id in &internal {
            for dep in self.edges.get(id).into_iter().flatten() {
                if internal.contains(dep) {
                    continue;
                }
                let p = &self.packages[dep];
                direct.insert(dep.clone(), self.entry(p));
            }
        }

        let mut transitive: BTreeMap<String, Entry> = BTreeMap::new();
        for id in &reachable {
            if internal.contains(id) {
                continue;
            }
            let p = &self.packages[id];
            transitive.insert(id.clone(), self.entry(p));
        }

        Ok(Graph {
            target: target.to_string(),
            root_version,
            direct: sorted(direct),
            transitive: sorted(transitive),
        })
    }
}

fn version_key(v: &str) -> (Vec<u64>, String) {
    let (base, pre) = v.split_once('-').unwrap_or((v, ""));
    let mut nums = Vec::new();
    for part in base.split('.') {
        nums.push(part.parse::<u64>().unwrap_or(0));
    }
    while nums.len() < 3 {
        nums.push(0);
    }
    // A release sorts after any prerelease of the same base version.
    let pre = if pre.is_empty() {
        "\u{10ffff}".to_string()
    } else {
        pre.to_string()
    };
    (nums, pre)
}

fn sorted(map: BTreeMap<String, Entry>) -> Vec<Entry> {
    let mut out: Vec<Entry> = map.into_values().collect();
    out.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| version_key(&a.version).cmp(&version_key(&b.version)))
            .then_with(|| a.version.cmp(&b.version))
    });
    out
}

fn rust_opt(v: &Option<String>) -> String {
    match v {
        Some(s) => format!("Some({s:?})"),
        None => "None".to_string(),
    }
}

fn render(
    targets: &[String],
    root_version: &str,
    lock_digest: &str,
    direct: &[Entry],
    transitive: &[Entry],
) -> String {
    let mut s = String::new();
    s.push_str(
        "// @generated by `scripts/generate-about-deps.sh`; do not edit by hand.\n\
         //\n\
         // Source: `cargo metadata --locked --filter-platform <target>` and the\n\
         // Cargo.lock digest. Regenerate after any dependency or lockfile change;\n\
         // the package build script rejects stale metadata.\n\
         //\n\
         // The constants below are consumed by build.rs (which validates the lock\n\
         // digest and target), the test suite and future tooling.\n\
         #![allow(dead_code)]\n\n",
    );
    writeln!(s, "pub const FORMAT_VERSION: u32 = {FORMAT_VERSION};").unwrap();
    let quoted_targets: Vec<String> = targets.iter().map(|t| format!("{t:?}")).collect();
    writeln!(
        s,
        "pub const TARGETS: &[&str] = &[{}];",
        quoted_targets.join(", ")
    )
    .unwrap();
    writeln!(s, "pub const ROOT_VERSION: &str = {root_version:?};").unwrap();
    writeln!(s, "pub const LOCK_DIGEST: &str = {lock_digest:?};").unwrap();
    s.push_str(
        "\n/// One third-party Rust crate in the resolved runtime graph.\n\
         #[derive(Clone, Copy, Debug, PartialEq, Eq)]\n\
         pub struct CrateEntry {\n\
         \x20   pub name: &'static str,\n\
         \x20   pub version: &'static str,\n\
         \x20   /// SPDX expression exactly as Cargo reported it, never simplified.\n\
         \x20   pub license: Option<&'static str>,\n\
         \x20   pub repository: Option<&'static str>,\n\
         \x20   pub homepage: Option<&'static str>,\n\
         \x20   /// Registry packages have a derivable crates.io URL.\n\
         \x20   pub crates_io: bool,\n\
         }\n",
    );
    for (name, list) in [("DIRECT", direct), ("TRANSITIVE", transitive)] {
        writeln!(
            s,
            "\n/// {name} third-party runtime crates, sorted by name then version."
        )
        .unwrap();
        writeln!(s, "pub static {name}: &[CrateEntry] = &[").unwrap();
        for e in list {
            s.push_str("    CrateEntry {\n");
            writeln!(s, "        name: {:?},", e.name).unwrap();
            writeln!(s, "        version: {:?},", e.version).unwrap();
            writeln!(s, "        license: {},", rust_opt(&e.license)).unwrap();
            writeln!(s, "        repository: {},", rust_opt(&e.repository)).unwrap();
            writeln!(s, "        homepage: {},", rust_opt(&e.homepage)).unwrap();
            writeln!(s, "        crates_io: {},", e.crates_io).unwrap();
            s.push_str("    },\n");
        }
        s.push_str("];\n");
    }
    s
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

struct Args {
    metadata: Vec<(String, PathBuf)>,
    lock: PathBuf,
    out: PathBuf,
    check: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut metadata = Vec::new();
    let mut lock = PathBuf::from("Cargo.lock");
    let mut out = PathBuf::from("crates/millscale-gui/src/about/deps_generated.rs");
    let mut check = false;
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--metadata" => {
                let value = it
                    .next()
                    .ok_or_else(|| "--metadata needs TARGET=PATH".to_string())?;
                let (target, path) = value
                    .split_once('=')
                    .ok_or_else(|| "--metadata needs TARGET=PATH".to_string())?;
                metadata.push((target.to_string(), PathBuf::from(path)));
            }
            "--lock" => lock = PathBuf::from(it.next().ok_or("--lock needs a path")?),
            "--out" => out = PathBuf::from(it.next().ok_or("--out needs a path")?),
            "--check" => check = true,
            "--write" => check = false,
            "-h" | "--help" => {
                println!(
                    "usage: millscale-about-deps --metadata TARGET=PATH [--metadata ...] \\\n\
                     \x20      --lock Cargo.lock --out FILE [--check]"
                );
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    if metadata.is_empty() {
        return Err("at least one --metadata TARGET=PATH is required".into());
    }
    Ok(Args {
        metadata,
        lock,
        out,
        check,
    })
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("about-deps: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let args = parse_args()?;
    let lock = std::fs::read(&args.lock)
        .map_err(|e| format!("cannot read {}: {e}", args.lock.display()))?;
    let digest = format!("{:016x}", fnv1a64(&lock));

    let mut graphs = Vec::new();
    for (target, path) in &args.metadata {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        graphs.push(parse_metadata(target, &text)?);
    }
    graphs.sort_by(|a, b| a.target.cmp(&b.target));
    let first = graphs
        .first()
        .ok_or_else(|| "no metadata graphs".to_string())?;
    for g in &graphs[1..] {
        if g.direct != first.direct || g.transitive != first.transitive {
            return Err(format!(
                "target graphs differ between {} and {}; extend the generator schema before \
                 claiming target-specific metadata",
                first.target, g.target
            ));
        }
    }
    let targets: Vec<String> = graphs.iter().map(|g| g.target.clone()).collect();
    let rendered = render(
        &targets,
        &first.root_version,
        &digest,
        &first.direct,
        &first.transitive,
    );

    if args.check {
        let existing = std::fs::read_to_string(&args.out)
            .map_err(|e| format!("cannot read {}: {e}", args.out.display()))?;
        if existing != rendered {
            return Err(format!(
                "{} is stale; run scripts/generate-about-deps.sh",
                args.out.display()
            ));
        }
        println!(
            "about-deps: metadata is current ({} direct, {} resolved)",
            first.direct.len(),
            first.transitive.len()
        );
        return Ok(());
    }

    if let Some(parent) = args.out.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    std::fs::write(&args.out, rendered)
        .map_err(|e| format!("cannot write {}: {e}", args.out.display()))?;
    println!(
        "about-deps: wrote {} ({} direct, {} resolved; targets {})",
        args.out.display(),
        first.direct.len(),
        first.transitive.len(),
        targets.join(", ")
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn package(
        id: &str,
        name: &str,
        version: &str,
        source: Option<&str>,
        license: Option<&str>,
        repository: Option<&str>,
        manifest: &str,
    ) -> Value {
        json!({
            "id": id,
            "name": name,
            "version": version,
            "source": source,
            "license": license,
            "repository": repository,
            "homepage": null,
            "manifest_path": manifest,
            "targets": [{"kind": ["lib"]}],
        })
    }

    fn proc_macro_package(id: &str, name: &str, manifest: &str) -> Value {
        let mut p = package(id, name, "1.0.0", None, Some("MIT"), None, manifest);
        p["targets"] = json!([{"kind": ["proc-macro"]}]);
        p
    }

    fn graph(
        members: &[&str],
        packages: Vec<Value>,
        edges: &[(&str, &str, Option<&str>)],
    ) -> Result<Graph, String> {
        let ids: Vec<String> = packages
            .iter()
            .filter_map(|p| p.get("id").and_then(Value::as_str).map(ToOwned::to_owned))
            .collect();
        let mut nodes: BTreeMap<String, Vec<Value>> = BTreeMap::new();
        for id in &ids {
            nodes.insert(id.clone(), Vec::new());
        }
        for (from, to, kind) in edges {
            let dep = json!({
                "pkg": to,
                "dep_kinds": [{"kind": kind, "target": null}],
            });
            nodes
                .get_mut(*from)
                .unwrap_or_else(|| panic!("missing from node {from}"))
                .push(dep);
        }
        let resolve_nodes: Vec<Value> = nodes
            .into_iter()
            .map(|(id, deps)| json!({"id": id, "deps": deps}))
            .collect();
        let root = json!({
            "packages": packages,
            "workspace_members": members,
            "workspace_root": "/repo",
            "resolve": {"nodes": resolve_nodes},
        });
        parse_metadata("x86_64-unknown-linux-gnu", &root.to_string())
    }

    fn fixture() -> Graph {
        graph(
            &[
                "/repo#millscale",
                "/repo#millscale-sys",
                "/repo#millscale-media",
                "/repo#millscale-bench",
            ],
            vec![
                package(
                    "/repo#millscale",
                    "millscale",
                    "1.2.3",
                    None,
                    Some("MIT"),
                    None,
                    "/repo/Cargo.toml",
                ),
                package(
                    "/repo#millscale-sys",
                    "millscale-sys",
                    "0.0.1",
                    None,
                    Some("MIT"),
                    None,
                    "/repo/crates/millscale-sys/Cargo.toml",
                ),
                package(
                    "/repo#millscale-media",
                    "millscale-media",
                    "0.1.0",
                    None,
                    Some("MIT"),
                    None,
                    "/repo/crates/millscale-media/Cargo.toml",
                ),
                package(
                    "/repo/vendor#wmv-decoder",
                    "wmv-decoder",
                    "0.2.0",
                    None,
                    Some("MPL-2.0"),
                    Some("https://example.invalid/wmv"),
                    "/repo/vendor/wmv-decoder/Cargo.toml",
                ),
                package(
                    "registry#serde_json",
                    "serde_json",
                    "1.0.154",
                    Some("registry+https://github.com/rust-lang/crates.io-index"),
                    Some("MIT OR Apache-2.0"),
                    Some("https://example.invalid/serde_json"),
                    "/cargo/serde_json/Cargo.toml",
                ),
                package(
                    "registry#hashbrown-1",
                    "hashbrown",
                    "0.15.5",
                    Some("registry+https://github.com/rust-lang/crates.io-index"),
                    Some("MIT OR Apache-2.0"),
                    None,
                    "/cargo/hashbrown1/Cargo.toml",
                ),
                package(
                    "registry#hashbrown-2",
                    "hashbrown",
                    "0.17.2",
                    Some("registry+https://github.com/rust-lang/crates.io-index"),
                    None,
                    None,
                    "/cargo/hashbrown2/Cargo.toml",
                ),
                package(
                    "registry#byteorder",
                    "byteorder",
                    "1.5.0",
                    Some("registry+https://github.com/rust-lang/crates.io-index"),
                    Some("Unlicense OR MIT"),
                    None,
                    "/cargo/byteorder/Cargo.toml",
                ),
                proc_macro_package(
                    "registry#derive-helper",
                    "derive-helper",
                    "/cargo/derive-helper/Cargo.toml",
                ),
                package(
                    "registry#synth",
                    "synth",
                    "1.0.0",
                    Some("registry+https://github.com/rust-lang/crates.io-index"),
                    Some("MIT"),
                    None,
                    "/cargo/synth/Cargo.toml",
                ),
                package(
                    "registry#build-only",
                    "build-only",
                    "1.0.0",
                    Some("registry+https://github.com/rust-lang/crates.io-index"),
                    Some("MIT"),
                    None,
                    "/cargo/build-only/Cargo.toml",
                ),
                package(
                    "registry#dev-only",
                    "dev-only",
                    "1.0.0",
                    Some("registry+https://github.com/rust-lang/crates.io-index"),
                    Some("MIT"),
                    None,
                    "/cargo/dev-only/Cargo.toml",
                ),
                package(
                    "/repo#millscale-bench",
                    "millscale-bench",
                    "0.0.1",
                    None,
                    Some("MIT"),
                    None,
                    "/repo/crates/millscale-bench/Cargo.toml",
                ),
                package(
                    "registry#bench-only",
                    "bench-only",
                    "1.0.0",
                    Some("registry+https://github.com/rust-lang/crates.io-index"),
                    Some("MIT"),
                    None,
                    "/cargo/bench-only/Cargo.toml",
                ),
            ],
            &[
                ("/repo#millscale", "/repo#millscale-sys", None),
                ("/repo#millscale", "/repo#millscale-media", None),
                ("/repo#millscale", "registry#serde_json", None),
                ("/repo#millscale", "registry#build-only", Some("build")),
                ("/repo#millscale", "registry#dev-only", Some("dev")),
                ("/repo#millscale-media", "/repo/vendor#wmv-decoder", None),
                ("/repo/vendor#wmv-decoder", "registry#byteorder", None),
                ("/repo#millscale-bench", "registry#bench-only", None),
                ("registry#serde_json", "registry#hashbrown-1", None),
                ("registry#serde_json", "registry#hashbrown-2", None),
            ],
        )
        .expect("fixture metadata parses")
    }

    #[test]
    fn direct_view_is_the_union_of_reachable_internal_crate_edges() {
        let g = fixture();
        let direct: Vec<&str> = g.direct.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(direct, ["serde_json", "wmv-decoder"]);
        assert!(!direct.contains(&"millscale-sys"));
        assert!(!direct.contains(&"millscale-media"));
    }

    #[test]
    fn transitive_view_is_the_complete_runtime_graph_and_keeps_duplicate_versions() {
        let g = fixture();
        let names: Vec<(&str, &str)> = g
            .transitive
            .iter()
            .map(|e| (e.name.as_str(), e.version.as_str()))
            .collect();
        assert_eq!(
            names,
            [
                ("byteorder", "1.5.0"),
                ("hashbrown", "0.15.5"),
                ("hashbrown", "0.17.2"),
                ("serde_json", "1.0.154"),
                ("wmv-decoder", "0.2.0"),
            ]
        );
    }

    #[test]
    fn development_build_and_benchmark_edges_are_absent() {
        let g = fixture();
        for e in g.direct.iter().chain(&g.transitive) {
            assert_ne!(e.name, "dev-only");
            assert_ne!(e.name, "build-only");
            assert_ne!(e.name, "bench-only");
            assert_ne!(e.name, "derive-helper");
            assert_ne!(e.name, "synth");
        }
    }

    #[test]
    fn license_expressions_are_preserved_verbatim_and_missing_metadata_is_not_fabricated() {
        let g = fixture();
        let serde = g
            .transitive
            .iter()
            .find(|e| e.name == "serde_json")
            .unwrap();
        assert_eq!(serde.license.as_deref(), Some("MIT OR Apache-2.0"));
        let hashbrown = g
            .transitive
            .iter()
            .find(|e| e.name == "hashbrown" && e.version == "0.17.2")
            .unwrap();
        assert_eq!(hashbrown.license, None);
    }

    #[test]
    fn path_vendored_third_party_crates_are_attributed() {
        let g = fixture();
        let wmv = g.direct.iter().find(|e| e.name == "wmv-decoder").unwrap();
        assert_eq!(wmv.version, "0.2.0");
        assert_eq!(wmv.license.as_deref(), Some("MPL-2.0"));
        assert!(!wmv.crates_io);
    }

    #[test]
    fn generated_output_is_deterministic_and_sorted() {
        let g = fixture();
        let a = render(
            &["x86_64-unknown-linux-gnu".to_string()],
            &g.root_version,
            "0123456789abcdef",
            &g.direct,
            &g.transitive,
        );
        let b = render(
            &["x86_64-unknown-linux-gnu".to_string()],
            &g.root_version,
            "0123456789abcdef",
            &g.direct,
            &g.transitive,
        );
        assert_eq!(a, b);
        let section = a.split("pub static TRANSITIVE").nth(1).unwrap();
        let hashbrown_pos = section.find("hashbrown").unwrap();
        let serde_pos = section.find("serde_json").unwrap();
        assert!(hashbrown_pos < serde_pos, "alphabetical order");
        assert!(a.contains("pub const ROOT_VERSION: &str = \"1.2.3\";"));
        assert!(a.contains("pub const TARGETS: &[&str] = &[\"x86_64-unknown-linux-gnu\"];"));
    }

    #[test]
    fn version_ordering_prefers_numeric_components_and_releases() {
        assert!(version_key("0.9.0") < version_key("0.10.0"));
        assert!(version_key("1.0.0-beta") < version_key("1.0.0"));
    }
}
