//! A network kept beside its data (`build_from_dir_cached`): built and
//! saved the first time, read back the next, built again when an input or
//! an option changed or the file cannot be read, and never an error for
//! the cache itself.

// the parameters are set as a caller outside the crate has to set them
#![allow(clippy::field_reassign_with_default)]

#[path = "../src/sample_data.rs"]
mod sample_data;

use peabiru_core::{
    apply_transit_scenario, build_from_dir, build_from_dir_cached, detailed_itineraries,
    transit_patterns, transit_travel_time_matrix, BuildOptions, CacheParams, CachedNetwork,
    Elevation, ItineraryParams, Network, TransitModification, TransitParams, NETWORK_CACHE_FILE,
};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// A new directory under the system's temporary one, removed when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("peabiru-cache-{}-{name}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A copy of the files `names` of `from` in a new temporary directory.
fn copy_of(from: &str, names: &[&str], name: &str) -> TempDir {
    let dir = TempDir::new(name);
    for f in names {
        std::fs::copy(Path::new(from).join(f), dir.0.join(f)).unwrap();
    }
    dir
}

fn cached(dir: &Path, opts: &BuildOptions, cache: &CacheParams) -> CachedNetwork {
    build_from_dir_cached(dir, opts, cache).unwrap()
}

/// The points of the São Paulo sample, `(lat, lon)`.
fn spo_points(spo: &str) -> Vec<(f64, f64)> {
    let text = std::fs::read_to_string(format!("{spo}/spo_points.csv")).unwrap();
    text.lines()
        .skip(1)
        .map(|line| {
            let f: Vec<&str> = line.split(',').collect();
            (f[2].parse().unwrap(), f[1].parse().unwrap())
        })
        .collect()
}

/// The outputs of a few functions, to compare two networks by.
fn outputs(net: &Network, pts: &[(f64, f64)], date: u32, time: i32) -> String {
    let mut p = TransitParams::default();
    p.date = date;
    p.departure_time = time;
    p.percentiles = vec![10, 50, 90];
    p.seed = Some(42);
    p.n_threads = 2;
    let matrix = transit_travel_time_matrix(net, pts, pts, &p).unwrap();
    let mut q = ItineraryParams::default();
    q.date = date;
    q.departure_time = time;
    q.n_threads = 2;
    let n = pts.len().min(12);
    let its = detailed_itineraries(net, &pts[..n], &pts[pts.len() - n..], &q).unwrap();
    let patterns = transit_patterns(net, true).unwrap();
    format!("{matrix:?}\n{its:?}\n{patterns:?}")
}

/// Move the modification time of `path` by `secs`, keeping its contents.
fn touch(path: &Path, secs: u64) {
    let file = std::fs::File::options().write(true).open(path).unwrap();
    let t = std::fs::metadata(path).unwrap().modified().unwrap();
    file.set_modified(t + Duration::from_secs(secs)).unwrap();
}

#[test]
fn the_cache_is_made_then_used_and_gives_the_same_network() {
    let Some(spo) = sample_data::spo() else {
        return;
    };
    let dir = copy_of(spo, &["spo_osm.pbf", "spo_gtfs.zip"], "same");
    let opts = BuildOptions::default();
    let mut cache = CacheParams::default();
    cache.notes = vec![("has_tif".to_string(), "false".to_string())];
    let file = dir.0.join(NETWORK_CACHE_FILE);

    let first = cached(&dir.0, &opts, &cache);
    assert!(!first.loaded);
    assert_eq!(first.reason.as_deref(), Some("there is no cache yet"));
    assert_eq!(first.save_error, None);
    assert_eq!(first.path, file);
    assert!(file.is_file());
    let canonical = std::fs::canonicalize(&dir.0).unwrap();
    assert_eq!(
        first.network.note("data_path"),
        Some(canonical.to_str().unwrap())
    );
    assert_eq!(first.network.note("has_tif"), Some("false"));
    // nothing else is left in the directory (no temporary file)
    let mut names: Vec<_> = std::fs::read_dir(&dir.0)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["peabiru.network", "spo_gtfs.zip", "spo_osm.pbf"]);

    let second = cached(&dir.0, &opts, &cache);
    assert!(second.loaded, "{:?}", second.reason);
    assert_eq!(second.reason, None);
    assert_eq!(second.network.to_bytes(), first.network.to_bytes());

    // the same results as a network built without the cache
    let pts = spo_points(spo);
    let plain = build_from_dir(&dir.0, &opts).unwrap();
    let expected = outputs(&plain, &pts, 20190513, 14 * 3600);
    assert_eq!(
        outputs(&second.network, &pts, 20190513, 14 * 3600),
        expected
    );
    assert_eq!(outputs(&first.network, &pts, 20190513, 14 * 3600), expected);

    // a rebuild asked for replaces a valid cache
    let mut again = cache.clone();
    again.rebuild = true;
    let rebuilt = cached(&dir.0, &opts, &again);
    assert!(!rebuilt.loaded);
    assert_eq!(rebuilt.reason.as_deref(), Some("a rebuild was asked for"));
    assert!(cached(&dir.0, &opts, &cache).loaded);

    // a directory moved elsewhere keeps its cache, with its new place
    let moved = TempDir::new("moved");
    std::fs::remove_dir_all(&moved.0).unwrap();
    std::fs::rename(&dir.0, &moved.0).unwrap();
    let there = cached(&moved.0, &opts, &cache);
    assert!(there.loaded, "{:?}", there.reason);
    let canonical = std::fs::canonicalize(&moved.0).unwrap();
    assert_eq!(
        there.network.note("data_path"),
        Some(canonical.to_str().unwrap())
    );
}

#[test]
fn a_changed_input_or_option_builds_again() {
    let Some(spo) = sample_data::spo() else {
        return;
    };
    let dir = copy_of(spo, &["spo_osm.pbf", "spo_gtfs.zip"], "changes");
    let d = &dir.0;
    let opts = BuildOptions::default();
    let cache = CacheParams::default();
    let built = |why: &str| {
        let c = cached(d, &opts, &cache);
        assert!(!c.loaded);
        assert_eq!(c.reason.as_deref(), Some(why));
        assert!(cached(d, &opts, &cache).loaded, "used once rebuilt");
        c
    };
    built("there is no cache yet");

    touch(&d.join("spo_osm.pbf"), 10);
    built("the file spo_osm.pbf changed");
    touch(&d.join("spo_gtfs.zip"), 10);
    built("the file spo_gtfs.zip changed");

    // replaced by another file of the same name, with the time it had
    let pbf = d.join("spo_osm.pbf");
    let t = std::fs::metadata(&pbf).unwrap().modified().unwrap();
    std::fs::remove_file(&pbf).unwrap();
    std::fs::write(&pbf, b"another file").unwrap();
    let f = std::fs::File::options().write(true).open(&pbf).unwrap();
    f.set_modified(t).unwrap();
    drop(f);
    // it does not build: an error of the build, and the cache stays
    assert!(build_from_dir_cached(d, &opts, &cache).is_err());
    std::fs::copy(Path::new(spo).join("spo_osm.pbf"), &pbf).unwrap();
    let f = std::fs::File::options().write(true).open(&pbf).unwrap();
    f.set_modified(t).unwrap();
    drop(f);
    assert!(cached(d, &opts, &cache).loaded);

    // a second feed, then without it
    std::fs::copy(d.join("spo_gtfs.zip"), d.join("other.zip")).unwrap();
    built("the file other.zip is new");
    std::fs::remove_file(d.join("other.zip")).unwrap();
    built("the file other.zip is gone");

    // a raster does not count without slope costs
    std::fs::write(d.join("relief.tif"), b"not read").unwrap();
    assert!(cached(d, &opts, &cache).loaded);
    std::fs::remove_file(d.join("relief.tif")).unwrap();

    // other options
    let mut o = opts.clone();
    o.ignore_gtfs_errors = true;
    let c = cached(d, &o, &cache);
    assert!(!c.loaded);
    assert_eq!(
        c.reason.as_deref(),
        Some("the cache was built with other options (now ignore_gtfs_errors=true)")
    );
    let c = cached(d, &opts, &cache);
    assert!(!c.loaded);
    let mut o = opts.clone();
    o.elevation = Elevation::Tobler;
    let c = cached(d, &o, &cache);
    assert_eq!(
        c.reason.as_deref(),
        Some("the cache was built with other options (now elevation=TOBLER)")
    );
    assert!(!cached(d, &opts, &cache).loaded);
    // nor one without the car hierarchy, nor the other way round
    let mut o = opts.clone();
    o.car_hierarchy = true;
    let c = cached(d, &o, &cache);
    assert!(!c.loaded && c.network.has_car_hierarchy());
    assert_eq!(
        c.reason.as_deref(),
        Some("the cache was built with other options (now car_hierarchy=true)")
    );
    let c = cached(d, &o, &cache);
    assert!(c.loaded && c.network.has_car_hierarchy());
    let c = cached(d, &opts, &cache);
    assert!(!c.loaded && !c.network.has_car_hierarchy());
    // and one for cars alone for none but that
    let streets = copy_of(spo, &["spo_osm.pbf"], "cars");
    let mut o = opts.clone();
    o.car_only = true;
    assert!(!cached(&streets.0, &opts, &cache).network.is_car_only());
    let c = cached(&streets.0, &o, &cache);
    assert!(!c.loaded && c.network.is_car_only());
    assert_eq!(
        c.reason.as_deref(),
        Some("the cache was built with other options (now car_only=true)")
    );
    let c = cached(&streets.0, &o, &cache);
    assert!(c.loaded && c.network.is_car_only());
    let c = cached(&streets.0, &opts, &cache);
    assert!(!c.loaded && !c.network.is_car_only());
    // a cache without street names does not stand for a network with them,
    // nor the other way round
    let mut o = opts.clone();
    o.street_names = true;
    let c = cached(d, &o, &cache);
    assert!(!c.loaded && c.network.has_street_names());
    assert_eq!(
        c.reason.as_deref(),
        Some("the cache was built with other options (now street_names=true)")
    );
    let c = cached(d, &o, &cache);
    assert!(c.loaded && c.network.has_street_names());
    let c = cached(d, &opts, &cache);
    assert!(!c.loaded && !c.network.has_street_names());
    assert_eq!(
        c.reason.as_deref(),
        Some("the cache was built with other options")
    );
    let c = cached(d, &opts, &cache);
    assert!(c.loaded && !c.network.has_street_names());
    let mut noted = CacheParams::default();
    noted.notes = vec![("has_tif".to_string(), "true".to_string())];
    let c = cached(d, &opts, &noted);
    assert!(!c.loaded);
    assert_eq!(
        c.reason.as_deref(),
        Some("the cache was built with other options (now \"has_tif\"=\"true\")")
    );
    assert!(cached(d, &opts, &noted).loaded);
    // the number of threads does not change the network
    let mut o = opts.clone();
    o.n_threads = 1;
    assert!(cached(d, &o, &noted).loaded);
}

/// Of the notes with the same key the last is the one of the network, built
/// or read, and the only one that the cache has to match.
#[test]
fn the_last_note_of_a_key_counts() {
    let Some(spo) = sample_data::spo() else {
        return;
    };
    let dir = copy_of(spo, &["spo_osm.pbf"], "notes");
    let opts = BuildOptions::default();
    let with = |values: &[&str]| {
        let mut cache = CacheParams::default();
        cache.notes = values
            .iter()
            .map(|v| ("k".to_string(), v.to_string()))
            .collect();
        let c = cached(&dir.0, &opts, &cache);
        assert_eq!(c.network.note("k"), values.last().copied(), "{values:?}");
        c.loaded
    };
    assert!(!with(&["a", "b"]));
    assert!(!with(&["b", "a"]));
    assert!(with(&["b", "a"]));
    assert!(with(&["a"]));
    assert!(with(&["c", "a"]));
    assert!(!with(&["a", "c"]));
}

#[test]
fn a_cache_that_cannot_be_used_is_replaced() {
    let Some(spo) = sample_data::spo() else {
        return;
    };
    let dir = copy_of(spo, &["spo_osm.pbf", "spo_gtfs.zip"], "bad");
    let d = &dir.0;
    let file = d.join(NETWORK_CACHE_FILE);
    let opts = BuildOptions::default();
    let cache = CacheParams::default();
    let first = cached(d, &opts, &cache);
    let bytes = std::fs::read(&file).unwrap();
    let rebuilt = |why: &str| {
        let c = cached(d, &opts, &cache);
        assert!(!c.loaded);
        assert!(
            c.reason.as_deref().unwrap().starts_with(why),
            "{:?}",
            c.reason
        );
        assert_eq!(c.save_error, None);
        assert_eq!(std::fs::read(&file).unwrap(), bytes);
        assert!(cached(d, &opts, &cache).loaded);
    };

    // cut short, damaged, not a network, empty
    std::fs::write(&file, &bytes[..bytes.len() / 2]).unwrap();
    rebuilt("the cache could not be read (");
    let mut flipped = bytes.clone();
    flipped[bytes.len() / 3] ^= 1;
    std::fs::write(&file, &flipped).unwrap();
    rebuilt("the cache could not be read (");
    std::fs::write(&file, b"something else").unwrap();
    rebuilt("the cache is not a saved network");
    std::fs::write(&file, b"").unwrap();
    rebuilt("the cache is not a saved network");

    // written by another version, or in another format
    let mut other = bytes.clone();
    other[16..48].fill(0);
    other[16..21].copy_from_slice(b"0.0.1");
    std::fs::write(&file, &other).unwrap();
    rebuilt("the cache was written by another version of peabiru (0.0.1)");
    let mut format = bytes.clone();
    format[8] = 5;
    std::fs::write(&file, &format).unwrap();
    rebuilt("the cache was written by another version of peabiru (format 5, ");

    // a network saved there by hand, and a scenario network
    let plain = build_from_dir(d, &opts).unwrap();
    plain.save(&file).unwrap();
    rebuilt("the file was not written as a cache");
    let scenario = apply_transit_scenario(
        &first.network,
        &[TransitModification::scale_frequency(["CPTM L07"], 2.0)],
    )
    .unwrap();
    scenario.save(&file).unwrap();
    rebuilt("the cache holds a scenario network");

    // a directory in place of the file: built, not saved, no error
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    let c = cached(d, &opts, &cache);
    assert!(!c.loaded);
    assert!(c.save_error.is_some());
}

#[cfg(unix)]
#[test]
fn a_directory_that_cannot_be_written_builds_without_the_cache() {
    use std::os::unix::fs::PermissionsExt as _;
    let Some(spo) = sample_data::spo() else {
        return;
    };
    let dir = copy_of(spo, &["spo_osm.pbf", "spo_gtfs.zip"], "readonly");
    let d = &dir.0;
    std::fs::set_permissions(d, std::fs::Permissions::from_mode(0o555)).unwrap();
    // root writes anyway: nothing to try
    let probe = d.join("probe");
    if std::fs::write(&probe, b"").is_ok() {
        let _ = std::fs::remove_file(&probe);
        std::fs::set_permissions(d, std::fs::Permissions::from_mode(0o755)).unwrap();
        return;
    }
    let opts = BuildOptions::default();
    let c = build_from_dir_cached(d, &opts, &CacheParams::default());
    std::fs::set_permissions(d, std::fs::Permissions::from_mode(0o755)).unwrap();
    let c = c.unwrap();
    assert!(!c.loaded);
    let e = c.save_error.expect("not saved");
    assert!(e.contains(NETWORK_CACHE_FILE), "{e}");
    assert!(!d.join(NETWORK_CACHE_FILE).exists());
    assert_eq!(
        c.network.transit().unwrap().n_stops(),
        build_from_dir(d, &opts)
            .unwrap()
            .transit()
            .unwrap()
            .n_stops()
    );
    assert_eq!(std::fs::read_dir(d).unwrap().count(), 2);
}

#[test]
fn builds_at_the_same_time_leave_one_whole_cache() {
    let Some(spo) = sample_data::spo() else {
        return;
    };
    let dir = copy_of(spo, &["spo_osm.pbf", "spo_gtfs.zip"], "race");
    let d = dir.0.clone();
    let runs: Vec<_> = (0..4)
        .map(|_| {
            let d = d.clone();
            std::thread::spawn(move || {
                let mut opts = BuildOptions::default();
                opts.n_threads = 1;
                build_from_dir_cached(&d, &opts, &CacheParams::default()).unwrap()
            })
        })
        .collect();
    let results: Vec<CachedNetwork> = runs.into_iter().map(|r| r.join().unwrap()).collect();
    for r in &results {
        assert_eq!(r.save_error, None);
    }
    let bytes = results[0].network.to_bytes();
    assert!(results.iter().all(|r| r.network.to_bytes() == bytes));
    let c = cached(&d, &BuildOptions::default(), &CacheParams::default());
    assert!(c.loaded, "{:?}", c.reason);
    assert_eq!(c.network.to_bytes(), bytes);
    // no temporary file left
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), 3);
}

/// With `PEABIRU_POA=<dir>`: the Porto Alegre sample (scheduled trips, two
/// feeds) read from its cache gives the outputs of the network built.
#[test]
fn porto_alegre_from_the_cache() {
    let Some(poa) = sample_data::poa() else {
        return;
    };
    let names = ["poa_osm.pbf", "poa_eptc.zip", "poa_trensurb.zip"];
    let dir = copy_of(&poa, &names, "poa");
    let opts = BuildOptions::default();
    let cache = CacheParams::default();
    let first = cached(&dir.0, &opts, &cache);
    assert!(!first.loaded);
    let second = cached(&dir.0, &opts, &cache);
    assert!(second.loaded, "{:?}", second.reason);
    // points on the streets of the network, spread over it
    let v = peabiru_core::street_vertices(&first.network);
    let step = v.lat.len() / 40;
    let pts: Vec<(f64, f64)> = (0..40)
        .map(|i| (v.lat[i * step], v.lon[i * step]))
        .collect();
    let plain = build_from_dir(&dir.0, &opts).unwrap();
    let expected = outputs(&plain, &pts, 20190513, 14 * 3600);
    assert_eq!(
        outputs(&second.network, &pts, 20190513, 14 * 3600),
        expected
    );
    assert_eq!(second.network.to_bytes(), first.network.to_bytes());
}
