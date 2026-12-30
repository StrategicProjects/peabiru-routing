//! The readers of GPX and KML files, good and bad.

use crate::matching::xml::DEEPEST;
use crate::{traces_from_bytes, RouteError, Trace};
use std::time::{Duration, Instant};

const GPX: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<gpx version="1.1" xmlns="http://www.topografix.com/GPX/1/1" xmlns:x="http://example.org">
  <!-- <trk> in a comment -->
  <metadata><name>not a track</name></metadata>
  <wpt lat="1" lon="2"><name>a place</name></wpt>
  <rte><name>Way &amp; back</name>
    <rtept lat="-23.5" lon="-46.6"><name>start</name></rtept>
    <rtept lon='-46.7' lat='-23.6'/>
  </rte>
  <trk>
    <name><![CDATA[Rua <A> ]]>&#x26; Pra&#231;a</name>
    <trkseg><trkpt lat="1.5" lon="2.5"><ele>7</ele><time>2026-12-30T10:00:00Z</time></trkpt>
      <trkpt x:lat="9" lat="1.6" lon="2.6"><extensions><trkpt lat="x"/></extensions></trkpt></trkseg>
    <trkseg></trkseg>
    <trkseg><trkpt lat="1.7" lon="2.7"/></trkseg>
  </trk>
  <trk><trkseg><trkpt lat="3" lon="4"/></trkseg></trk>
</gpx>
"#;

const KML: &str = r#"<?xml version="1.0"?>
<kml xmlns="http://www.opengis.net/kml/2.2" xmlns:gx="http://www.google.com/kml/ext/2.2">
<Document><name>all</name>
  <Placemark><name>a point</name><Point><coordinates>1,2</coordinates></Point></Placemark>
  <Placemark><name>ida é volta</name><MultiGeometry>
    <LineString><tessellate>1</tessellate><coordinates>
      -46.6,-23.5,760.2 -46.7,-23.6
      -46.8,-23.7<!-- a comment -->,0
    </coordinates></LineString>
    <LineString><coordinates>1,2 3,4</coordinates></LineString>
    <Polygon><outerBoundaryIs><LinearRing><coordinates>0,0 1,1 0,1 0,0</coordinates></LinearRing></outerBoundaryIs></Polygon>
  </MultiGeometry></Placemark>
  <Folder><Placemark><gx:Track><when>2026-12-30T10:00:00Z</when>
    <gx:coord>5 6 7</gx:coord><gx:coord> 5.5 6.5 </gx:coord></gx:Track></Placemark></Folder>
</Document></kml>
"#;

fn read(name: &str, text: &str) -> Vec<Trace> {
    traces_from_bytes(name, text.as_bytes()).unwrap()
}

/// Id and points of each.
fn told(traces: &[Trace]) -> Vec<(&str, &[(f64, f64)])> {
    traces.iter().map(|t| (&*t.id, &*t.points)).collect()
}

/// The message of the error of a file.
#[track_caller]
fn error(name: &str, bytes: &[u8]) -> String {
    match traces_from_bytes(name, bytes) {
        Err(RouteError::Invalid(m)) => m,
        other => panic!("{other:?}"),
    }
}

/// The error says the byte where `found` first is, and why.
#[track_caller]
fn error_at(name: &str, text: &str, found: &str, why: &str) {
    let at = text.find(found).unwrap() + 1;
    let m = error(name, text.as_bytes());
    let start = format!("{name}: byte {at}: ");
    assert!(
        m.starts_with(&start) && m.contains(why),
        "{start}{why}: {m}"
    );
}

#[test]
fn gpx_tracks_and_routes() {
    let traces = read("dir/A.GPX", GPX);
    assert_eq!(
        told(&traces),
        [
            ("Way & back", &[(-23.5, -46.6), (-23.6, -46.7)][..]),
            ("Rua <A> & Praça", &[(1.5, 2.5), (1.6, 2.6)]),
            ("Rua <A> & Praça/2", &[(1.7, 2.7)]),
            ("3", &[(3.0, 4.0)]),
        ]
    );
    // a byte order mark changes nothing
    assert_eq!(read("a.gpx", &format!("\u{feff}{GPX}")), traces);
}

#[test]
fn kml_lines_and_tracks() {
    let traces = read("a.kml", KML);
    let line: &[(f64, f64)] = &[(-23.5, -46.6), (-23.6, -46.7), (-23.7, -46.8)];
    assert_eq!(
        told(&traces),
        [
            ("ida é volta", line),
            ("ida é volta/2", &[(2.0, 1.0), (4.0, 3.0)]),
            ("2", &[(6.0, 5.0), (6.5, 5.5)]),
        ]
    );
    // the name after the line, and lines of no placemark
    let t = read(
        "a.kml",
        "<kml><Placemark><LineString><coordinates>1,2</coordinates></LineString>\
         <name>late</name></Placemark><LineString><coordinates>3,4</coordinates></LineString>\
         <Track><coord>5 6</coord></Track></kml>",
    );
    let ids: Vec<&str> = t.iter().map(|t| &*t.id).collect();
    assert_eq!(ids, ["late", "2", "3"]);
}

#[test]
fn ids_are_never_two_alike() {
    let ids = |names: &[&str]| -> Vec<String> {
        let track = |n: &&str| {
            let seg = r#"<trkseg><trkpt lat="1" lon="1"/></trkseg>"#;
            format!("<trk><name>{n}</name>{seg}{seg}</trk>")
        };
        let tracks: String = names.iter().map(track).collect();
        let traces = read("a.gpx", &format!("<gpx>{tracks}</gpx>"));
        traces.into_iter().map(|t| t.id).collect()
    };
    assert_eq!(ids(&["a", " "]), ["a", "a/2", "2", "2/2"]);
    assert_eq!(ids(&["a", "b", "a"]), ["1", "1/2", "b", "b/2", "3", "3/2"]);
    // a name that is the number of another, or a second trace of it
    assert_eq!(ids(&["2", ""]), ["1", "1/2", "2", "2/2"]);
    assert_eq!(ids(&["a", "a/2"]), ["1", "1/2", "2", "2/2"]);
}

#[test]
fn what_is_not_read_is_an_error() {
    let no_trace = error("a.gpx", br#"<gpx><wpt lat="1" lon="2"/></gpx>"#);
    assert!(no_trace.contains("waypoints alone"), "{no_trace}");
    assert!(error("a.kml", b"<kml/>").contains("there are no lines"));
    assert!(error("a.kmz", b"").contains("unzip"));
    assert!(error("a.kml", b"PK\x03\x04rest").contains("unzip"));
    assert!(error("a.fit", b"").contains("a.fit: a trace is read from"));
    let missing = crate::read_traces("no/such/file.gpx").unwrap_err();
    assert!(missing.to_string().starts_with("no/such/file.gpx: "));

    error_at(
        "a.gpx",
        "<kml/>",
        "<kml",
        "the document is <kml>, not <gpx>",
    );
    error_at("a.gpx", "<!DOCTYPE gpx><gpx/>", "<!D", "not supported");
    error_at("a.gpx", " text", " text", "outside of the elements");
    error_at("a.gpx", "<gpx></trk>", "</trk", "</trk> closes <gpx>");
    error_at("a.gpx", "<gpx/></gpx>", "</gpx", "closes nothing");
    error_at(
        "a.gpx",
        "<gpx/><rte/>",
        "<rte",
        "after the end of the document",
    );
    let latin = "<?xml version='1.0' encoding='ISO-8859-1'?><gpx>\u{e7}</gpx>";
    error_at("a.gpx", latin, "\u{e7}", "it is in ISO-8859-1");
    let m = error("a.gpx", b"\xef\xbb\xbf<gpx>\xff</gpx>");
    assert!(m.contains("byte 9: the text is not UTF-8"), "{m}");
}

/// Documents whose elements are where they should not be.
#[test]
fn elements_out_of_place() {
    let kml = |inside: &str, found: &str, why: &str| {
        error_at("a.kml", &format!("<kml>{inside}</kml>"), found, why);
    };
    let second = "<Placemark ><gx:coord>1 2</gx:coord></Placemark>";
    kml(
        &format!("<Placemark><gx:Track>{second}</gx:Track></Placemark>"),
        "<Placemark >",
        "<Placemark> inside a <gx:Track>",
    );
    kml(
        &format!("<Placemark>{second}</Placemark>"),
        "<Placemark >",
        "<Placemark> inside a <Placemark>",
    );
    kml(
        "<gx:Track><gx:Track ><gx:coord>1 2</gx:coord></gx:Track></gx:Track>",
        "<gx:Track >",
        "<Track> inside a <gx:Track>",
    );
    kml(
        "<LineString><coordinates>1,2 <b>3,4</b></coordinates></LineString>",
        "<b>",
        "<b> inside a <coordinates>",
    );
    kml(
        "<gx:Track><gx:coord> </gx:coord></gx:Track>",
        " </gx:coord",
        "without a longitude",
    );
    // a coord of no track is no point of any
    assert!(error("a.kml", b"<kml><coord>1 2</coord></kml>").contains("there are no lines"));
    assert!(error("a.gpx", br#"<gpx><trkpt lat="1" lon="2"/></gpx>"#).contains("there are no"));
    // a line between the points of a track is another line
    let t = read(
        "a.kml",
        "<kml><Placemark><Track><coord>1 2</coord><LineString><coordinates>5,6</coordinates>\
         </LineString><coord>3 4</coord></Track></Placemark></kml>",
    );
    assert_eq!(told(&t)[1].1, [(2.0, 1.0), (4.0, 3.0)]);
}

/// Text that ends too soon, at every kind of place.
#[test]
fn text_that_has_no_end() {
    for (rest, why) in [
        ("<!-- a", "a comment has no end"),
        ("<![CDATA[ a", "a CDATA section has no end"),
        ("<?a", "an instruction has no end"),
        ("<trk", "<trk> is not well formed"),
        ("<trk a", "the attribute a has no value"),
        ("<trk a=", "is not in quotes"),
        ("<trk a='", "the value of an attribute has no end"),
        ("<", "a name is expected"),
        ("</", "a name is expected"),
        ("</gpx", "</gpx> has no end"),
        ("&amp", "an entity"),
        ("&#x110000;", "an entity"),
        ("&#0;", "an entity"),
        ("&#99999999999999999999;", "an entity"),
        ("<trk>", "the file ends inside <trk>"),
    ] {
        let m = error("a.gpx", format!("<gpx>{rest}").as_bytes());
        assert!(m.contains(why), "{rest}: {m}");
    }
}

/// Bytes cut, left out and changed: an answer or an error, never a panic.
#[test]
fn spoilt_files_never_panic() {
    let mut read = 0;
    let mut try_it = |name: &str, bytes: &[u8]| {
        read += usize::from(traces_from_bytes(name, bytes).is_ok());
    };
    for (name, text) in [("a.gpx", GPX), ("a.kml", KML)] {
        let bytes = text.as_bytes();
        for end in 0..=bytes.len() {
            try_it(name, &bytes[..end]);
            try_it(name, &bytes[end..]);
        }
        let mut rng = crate::street::link::tests::Rng(0x2545_f491_4f6c_dd1d);
        let mut spoilt = bytes.to_vec();
        for round in 0..40_000 {
            if round % 8 == 0 {
                spoilt = bytes.to_vec();
            }
            let i = (rng.next() % spoilt.len() as u64) as usize;
            let j = (rng.next() % spoilt.len() as u64) as usize;
            match rng.next() % 5 {
                0 => spoilt[i] ^= 1 << (rng.next() % 8),
                1 => {
                    spoilt.remove(i);
                }
                2 => spoilt[i] = b"<>/&;'\"=! \xc3"[(rng.next() % 11) as usize],
                3 => spoilt.swap(i, j),
                // a piece of the file twice
                _ => {
                    let piece = spoilt[i.min(j)..i.max(j).min(i.min(j) + 60)].to_vec();
                    spoilt.splice(i..i, piece);
                }
            }
            try_it(name, &spoilt);
        }
    }
    // some of them are still good
    assert!(read > 1000, "{read}");
}

/// The time grows with the length of the file and nothing else.
#[test]
fn long_and_deep_files_are_read_at_once() {
    let start = Instant::now();
    let n = 100_000;
    for name in ["a.gpx", "a.kml"] {
        let root = &name[2..];
        let deep = format!("<{root}>{}", "<a>".repeat(n));
        let m = error(name, deep.as_bytes());
        assert!(m.contains("<a> is inside 256 others"), "{m}");
        // as deep as it may be
        let k = DEEPEST - 1;
        let least = format!("<{root}>{}{}</{root}>", "<a>".repeat(k), "</a>".repeat(k));
        assert!(error(name, least.as_bytes()).contains("there are no"));
        for bad in ["<!--", "<a b='", "&", "<![CDATA[", "<a ", "</a>", "\u{e9}"] {
            let _ = traces_from_bytes(name, format!("<{root}>{}", bad.repeat(n)).as_bytes());
        }
    }
    let point = r#"<trkpt lat="1" lon="2"/>"#.repeat(n);
    let text = format!("<gpx><trk><trkseg>{point}</trkseg></trk></gpx>");
    assert_eq!(read("a.gpx", &text)[0].points.len(), n);
    let tracks = r#"<trk><trkseg><trkpt lat="1" lon="2"/></trkseg></trk>"#.repeat(n);
    assert_eq!(read("a.gpx", &format!("<gpx>{tracks}</gpx>")).len(), n);
    let tuples = "<!-- -->1,2 ".repeat(n);
    let line = format!("<LineString><coordinates>{tuples}</coordinates></LineString>");
    assert_eq!(
        read("a.kml", &format!("<kml>{line}</kml>"))[0].points.len(),
        n
    );
    let marks = "<Placemark><Track><coord>1 2</coord></Track></Placemark>".repeat(n);
    assert_eq!(read("a.kml", &format!("<kml>{marks}</kml>")).len(), n);
    let took = start.elapsed();
    assert!(took < Duration::from_secs(20), "{took:?}");
}

#[test]
fn points_that_are_no_places() {
    for (point, why) in [
        (r#"<trkpt lat="1"/>"#, "<trkpt> has no lon"),
        (r#"<trkpt lat="91" lon="1"/>"#, "'91' is not a latitude"),
        (
            r#"<trkpt lat="1" lon="-181"/>"#,
            "'-181' is not a longitude",
        ),
        (r#"<trkpt lat="nan" lon="1"/>"#, "'nan' is not a latitude"),
        (r#"<trkpt lat="1,5" lon="1"/>"#, "'1,5' is not a latitude"),
        (r#"<trkpt lat="&nbsp;" lon="1"/>"#, "an entity"),
    ] {
        let text = format!("<gpx><trk><trkseg>{point}</trkseg></trk></gpx>");
        let at = if why == "an entity" { "&" } else { "<trkpt" };
        error_at("a.gpx", &text, at, why);
    }
    for (tuple, why) in [
        ("7", "is not longitude,latitude,height"),
        ("7,8,9,10", "is not longitude,latitude,height"),
        ("7,", "'' is not a latitude"),
        ("7,8,x", "the height"),
    ] {
        let text =
            format!("<kml><LineString><coordinates>1,2\n {tuple}</coordinates></LineString></kml>");
        error_at("a.kml", &text, &format!("{tuple}<"), why);
    }
}
