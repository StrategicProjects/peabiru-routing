//! A built network kept beside its data and read back next time
//! ([`build_from_dir_cached`]).
//!
//! The cache is a file saved by [`Network::save`] (in the same format)
//! whose note [`CACHE_KEY_NOTE`] describes what it was built
//! from: the version of peabiru-core, the build options that change the
//! network, the caller's notes, and the name, size and modification time
//! of each input file, in the order the build reads them. The cache is
//! used only when that description is the one the directory gives now.
//! Size and modification time are what build tools compare: a hash of the
//! contents would take seconds for a large `.pbf` file, about what a load
//! saves, so a file replaced by another of the same size and the same
//! modification time (copied with its times kept, say) is not noticed.

use crate::{BuildOptions, Network, NetworkError};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The name of the cache file that [`build_from_dir_cached`] keeps in the
/// data directory.
pub const NETWORK_CACHE_FILE: &str = "peabiru.network";

/// The note of a cached network that describes the inputs it was built
/// from.
const CACHE_KEY_NOTE: &str = "cache_key";

/// How [`build_from_dir_cached`] uses the cache. Fill it in by changing
/// the fields of [`CacheParams::default()`].
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct CacheParams {
    /// Build the network and replace the cache even when the cache is
    /// valid (`false` by default).
    pub rebuild: bool,
    /// Notes to keep with the network (as [`Network::set_note`] does),
    /// which are part of what the cache must match: a cache saved with
    /// other notes is built again. The packages give here what they
    /// derive from the directory besides the build options (`has_tif`). Of
    /// several with the same key, the last counts.
    pub notes: Vec<(String, String)>,
}

/// What [`build_from_dir_cached`] returns: the network and whether it was
/// read from the cache.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct CachedNetwork {
    /// The network, with the notes of [`CacheParams::notes`] and
    /// `data_path`, the directory it was built from (canonical).
    pub network: Network,
    /// The cache file.
    pub path: PathBuf,
    /// Whether the network was read from the cache.
    pub loaded: bool,
    /// Why the cache was not used, when the network was built: no cache
    /// yet, an input file that is new, changed or gone, other build
    /// options, another version of peabiru, a file that cannot be read.
    pub reason: Option<String>,
    /// Why the network just built could not be saved as the cache (a
    /// directory that cannot be written, say). The network is good; only
    /// the next call builds it again.
    pub save_error: Option<String>,
}

/// [`build_from_dir`](crate::build_from_dir), keeping the network in the
/// file [`NETWORK_CACHE_FILE`] of `dir` and reading it from there next
/// time, in a fraction of the time of a build, while the inputs and
/// options are the same.
///
/// The cache is valid when it was saved by this version of peabiru-core
/// from the same files with the same options: the `.pbf` file, the GTFS
/// `.zip` feeds in the order the directory lists them and, with slope
/// costs ([`BuildOptions::elevation`]), the `.tif` raster (and a `.prj`
/// file beside it), each by its name, size and modification time;
/// [`BuildOptions::elevation`], [`BuildOptions::ignore_gtfs_errors`],
/// [`BuildOptions::street_names`], [`BuildOptions::car_hierarchy`],
/// [`BuildOptions::car_only`], [`BuildOptions::surface_speeds`],
/// [`BuildOptions::road_features`], [`BuildOptions::untagged_streets`]
/// and [`CacheParams::notes`]. A network read from a valid cache gives the same results as the one built, in
/// every function (it is the network that was saved, see
/// [`Network::save`]). Size and modification time are what is compared,
/// not the contents: a file replaced by another of the same size and
/// modification time is not noticed (delete the cache, or use
/// [`CacheParams::rebuild`]).
///
/// A cache that is missing, stale, of another version, cut short or
/// damaged is never an error: the network is built and the cache
/// replaced, and [`CachedNetwork::reason`] says why. The cache is written
/// as [`Network::save`] writes, to a temporary file renamed into place,
/// so that builds running at the same time leave one whole file. A cache
/// that cannot be written is not an error either:
/// [`CachedNetwork::save_error`] says why. Errors are those of the build.
///
/// What [`Network::save`] leaves out (the contraction hierarchies of street
/// matrices, grid links)
/// is not in the cache either; a network read from it makes them again
/// when first needed.
pub fn build_from_dir_cached(
    dir: impl AsRef<Path>,
    opts: &BuildOptions,
    cache: &CacheParams,
) -> Result<CachedNetwork, NetworkError> {
    let dir = dir.as_ref();
    let path = dir.join(NETWORK_CACHE_FILE);
    let data_path = std::fs::canonicalize(dir)
        .unwrap_or_else(|_| dir.to_path_buf())
        .to_string_lossy()
        .into_owned();
    // one value to a key, in what the cache must match and in the network
    let mut notes = BTreeMap::new();
    for (k, v) in &cache.notes {
        notes.insert(k.as_str(), v.as_str());
    }
    // described before the build, so that a file changed while it runs
    // makes the next call build again
    let key = input_key(dir, opts, &notes);
    let reason = match &key {
        Err(e) => format!("the directory could not be listed ({e})"),
        Ok(_) if cache.rebuild => "a rebuild was asked for".to_string(),
        Ok(key) => match read_cache(&path, key) {
            Ok(mut network) => {
                network.set_note("data_path", &data_path);
                return Ok(CachedNetwork {
                    network,
                    path,
                    loaded: true,
                    reason: None,
                    save_error: None,
                });
            }
            Err(reason) => reason,
        },
    };
    let mut network = crate::build_from_dir(dir, opts)?;
    for (k, v) in &notes {
        network.set_note(k, v);
    }
    network.set_note("data_path", &data_path);
    let save_error = match &key {
        Ok(key) => {
            network.set_note(CACHE_KEY_NOTE, key);
            network.save(&path).err().map(|e| e.to_string())
        }
        Err(e) => Some(format!("the directory could not be listed ({e})")),
    };
    Ok(CachedNetwork {
        network,
        path,
        loaded: false,
        reason: Some(reason),
        save_error,
    })
}

/// The cache at `path` if it is valid for `key`, or why not.
fn read_cache(path: &Path, key: &str) -> Result<Network, String> {
    use std::io::Read as _;
    let mut file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err("there is no cache yet".to_string())
        }
        Err(e) => return Err(format!("the cache could not be read ({e})")),
    };
    // the header first: a file of another version is not read through
    let mut head = Vec::new();
    let _ = file.by_ref().take(48).read_to_end(&mut head);
    drop(file);
    match super::header_version(&head) {
        None => return Err("the cache is not a saved network".to_string()),
        Some(by) if by != crate::VERSION => {
            return Err(format!(
                "the cache was written by another version of peabiru ({by})"
            ))
        }
        Some(_) => {}
    }
    let network = Network::load(path).map_err(|e| format!("the cache could not be read ({e})"))?;
    if !network.scenario().is_empty() {
        return Err("the cache holds a scenario network".to_string());
    }
    match network.note(CACHE_KEY_NOTE) {
        None => Err("the file was not written as a cache".to_string()),
        Some(old) if old == key => Ok(network),
        Some(old) => Err(difference(old, key)),
    }
}

/// The description of the inputs of a build of `dir` with `opts` and
/// `notes`, one line each.
fn input_key(
    dir: &Path,
    opts: &BuildOptions,
    notes: &BTreeMap<&str, &str>,
) -> std::io::Result<String> {
    use crate::transit::layer::has_suffix;
    use std::fmt::Write as _;
    let mut key = String::new();
    let _ = writeln!(key, "peabiru-core\t{}", crate::VERSION);
    let _ = writeln!(key, "option\televation={}", opts.elevation.name());
    let _ = writeln!(
        key,
        "option\tignore_gtfs_errors={}",
        opts.ignore_gtfs_errors
    );
    // only when set: the caches of networks without names stay as they are
    if opts.street_names {
        let _ = writeln!(key, "option\tstreet_names=true");
    }
    // the same for the car hierarchy
    if opts.car_hierarchy {
        let _ = writeln!(key, "option\tcar_hierarchy=true");
    }
    // and for a network for cars alone
    if opts.car_only {
        let _ = writeln!(key, "option\tcar_only=true");
    }
    if let Some(speeds) = &opts.surface_speeds {
        let _ = write!(key, "option\tsurface_speeds=");
        for (name, value) in speeds.values() {
            let _ = write!(key, "{name}:{value:?},");
        }
        key.push('\n');
    }
    if opts.road_features {
        let _ = writeln!(key, "option\troad_features=true");
    }
    if (opts.surface_speeds.is_some() || opts.road_features)
        && opts.untagged_streets != Default::default()
    {
        let rows = &opts.untagged_streets.unpaved_below;
        let _ = writeln!(key, "option\tuntagged_streets={rows:?}");
    }
    for (k, v) in notes {
        let _ = writeln!(key, "option\t{k:?}={v:?}");
    }
    // as the build finds them: the last `.pbf` listed, the feeds in the
    // order listed, the rasters (with slope costs only)
    let (mut pbf, mut feeds, mut rasters) = (None, Vec::new(), Vec::new());
    for e in std::fs::read_dir(dir)? {
        let e = e?;
        let name = e.file_name();
        if has_suffix(&name, ".pbf") {
            pbf = Some(e.path());
        }
        if has_suffix(&name, ".zip") {
            feeds.push(e.path());
        }
        if has_suffix(&name, ".tif") || has_suffix(&name, ".tiff") {
            rasters.push(e.path());
        }
    }
    let mut file = |kind: &str, p: &Path| -> std::io::Result<()> {
        let name = p.file_name().unwrap_or_default().to_string_lossy();
        let meta = std::fs::metadata(p)?;
        let time = match meta
            .modified()
            .map(|t| t.duration_since(std::time::UNIX_EPOCH))
        {
            Ok(Ok(d)) => format!("{}.{:09}", d.as_secs(), d.subsec_nanos()),
            Ok(Err(e)) => format!(
                "-{}.{:09}",
                e.duration().as_secs(),
                e.duration().subsec_nanos()
            ),
            Err(_) => "?".to_string(),
        };
        let _ = writeln!(key, "{kind}\t{name:?}\t{}\t{time}", meta.len());
        Ok(())
    };
    if let Some(p) = &pbf {
        file("pbf", p)?;
    }
    for p in &feeds {
        file("gtfs", p)?;
    }
    if opts.elevation != crate::Elevation::None {
        rasters.sort();
        for p in &rasters {
            file("raster", p)?;
            let prj = p.with_extension("prj");
            if prj.exists() {
                file("raster", &prj)?;
            }
        }
    }
    Ok(key)
}

/// Why a cache described by `old` is not valid for `new`.
fn difference(old: &str, new: &str) -> String {
    let split = |s: &str| -> Vec<(String, String)> {
        s.lines()
            .map(|l| {
                let mut f = l.splitn(3, '\t');
                let kind = f.next().unwrap_or("").to_string();
                let name = f.next().unwrap_or("").to_string();
                (kind, name)
            })
            .collect()
    };
    let (o, n) = (split(old), split(new));
    let line = |s: &str, kind: &str, name: &str| -> Option<String> {
        s.lines()
            .find(|l| {
                let mut f = l.splitn(3, '\t');
                f.next() == Some(kind) && f.next() == Some(name)
            })
            .map(str::to_string)
    };
    let version = |s: &str| line(s, "peabiru-core", crate::VERSION);
    if version(old).is_none() {
        let by = old
            .lines()
            .next()
            .and_then(|l| l.strip_prefix("peabiru-core\t"))
            .unwrap_or("unknown");
        return format!("the cache was written by another version of peabiru ({by})");
    }
    let options = |v: &[(String, String)]| -> Vec<String> {
        v.iter()
            .filter(|(k, _)| k == "option")
            .map(|(_, n)| n.clone())
            .collect()
    };
    let (oo, no) = (options(&o), options(&n));
    if oo != no {
        let changed: Vec<String> = no.iter().filter(|x| !oo.contains(x)).cloned().collect();
        return if changed.is_empty() {
            "the cache was built with other options".to_string()
        } else {
            format!(
                "the cache was built with other options (now {})",
                changed.join(", ")
            )
        };
    }
    let files = |v: &[(String, String)]| -> Vec<(String, String)> {
        v.iter()
            .filter(|(k, _)| k != "option" && k != "peabiru-core")
            .cloned()
            .collect()
    };
    let (of, nf) = (files(&o), files(&n));
    // a file's name as written in the key, without its quotes
    let shown = |name: &str| name.trim_matches('"').to_string();
    for (kind, name) in &nf {
        match line(old, kind, name) {
            None => return format!("the file {} is new", shown(name)),
            Some(l) if Some(&l) != line(new, kind, name).as_ref() => {
                return format!("the file {} changed", shown(name))
            }
            Some(_) => {}
        }
    }
    for (kind, name) in &of {
        if line(new, kind, name).is_none() {
            return format!("the file {} is gone", shown(name));
        }
    }
    "the GTFS feeds are listed in another order".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A key of `version`, `elevation` and files `(kind, name, size)`.
    fn key(version: &str, elevation: &str, files: &[(&str, &str, u32)]) -> String {
        let mut k = format!("peabiru-core\t{version}\noption\televation={elevation}\n");
        for (kind, name, size) in files {
            k.push_str(&format!("{kind}\t{name:?}\t{size}\t1.000000000\n"));
        }
        k
    }

    #[test]
    fn differences_are_named() {
        let v = crate::VERSION;
        let files = [
            ("pbf", "a.pbf", 10),
            ("gtfs", "f.zip", 5),
            ("gtfs", "g.zip", 5),
        ];
        let now = key(v, "NONE", &files);
        assert_eq!(
            difference(&key("0.0.1", "NONE", &files), &now),
            "the cache was written by another version of peabiru (0.0.1)"
        );
        assert_eq!(
            difference(&key(v, "TOBLER", &files), &now),
            "the cache was built with other options (now elevation=NONE)"
        );
        let changed = [
            ("pbf", "a.pbf", 10),
            ("gtfs", "f.zip", 6),
            ("gtfs", "g.zip", 5),
        ];
        assert_eq!(
            difference(&key(v, "NONE", &changed), &now),
            "the file f.zip changed"
        );
        let fewer = key(v, "NONE", &files[..2]);
        assert_eq!(difference(&fewer, &now), "the file g.zip is new");
        assert_eq!(difference(&now, &fewer), "the file g.zip is gone");
        let swapped = [
            ("pbf", "a.pbf", 10),
            ("gtfs", "g.zip", 5),
            ("gtfs", "f.zip", 5),
        ];
        assert_eq!(
            difference(&key(v, "NONE", &swapped), &now),
            "the GTFS feeds are listed in another order"
        );
    }
}
