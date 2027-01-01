//! The readers of GPX, KML and GeoJSON files, good and bad.

use crate::elevation::crs::lookup;
use crate::matching::xml::DEEPEST;
use crate::unstable::traces_from_bytes_with_note;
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

const GEOJSON: &str = r#"{
  "name": "rides", "features": [
    { "type": "Feature", "properties": { "name": "ida \u00e9 \ud83d\ude97 \"volta\"\/", "n": -1.5e+3 },
      "geometry": { "type": "LineString", "coordinates": [ [-46.6, -23.5, 760.2], [-4.67E1, -23.6, null] ] } },
    { "type": "Feature", "properties": null, "geometry": null },
    { "geometry": { "coordinates": [[[1, 2], [3, 4]], [], [[5e0, 60.0e-1]]], "type": "MultiLineString" },
      "type": "Feature", "bbox": [true, false, {}, []] },
    { "type": "Feature", "id": 7, "geometry": { "type": "GeometryCollection", "geometries": [
      { "type": "Point", "coordinates": [0, 0] }, { "type": "LineString", "coordinates": [[7, 8]] },
      { "type": "GeometryCollection", "geometries": [{ "type": "LineString", "coordinates": [[9, 10]] }] },
      { "type": "Polygon", "coordinates": [[[0, 0], [1, 1], [0, 1], [0, 0]]] } ] } },
    { "\u0074ype": "LineString", "coordinates": [[11, 12]] }
  ], "crs": { "type": "name", "properties": { "name": "urn:ogc:def:crs:OGC:1.3:CRS84" } },
  "type": "FeatureCollection"
}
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
    assert!(
        error("a.fit", b"").contains("a.fit: a trace is read from a .gpx, .kml, .geojson or .json")
    );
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
    for (name, text) in [("a.gpx", GPX), ("a.kml", KML), ("a.geojson", GEOJSON)] {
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
                2 if name == "a.geojson" => {
                    spoilt[i] = b"[]{},:\"\\-.e0u\xc3"[(rng.next() % 14) as usize];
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

    let name = "a.json";
    for deep in ["[", r#"{"a":"#, r#"{"geometry":"#, r#"{"geometries":["#] {
        let m = error(name, deep.repeat(n).as_bytes());
        assert!(m.contains("a value is inside 256 others"), "{m}");
    }
    let k = DEEPEST / 2 - 2;
    let within = |inside: &str| {
        let open = r#"{"type":"GeometryCollection","geometries":["#.repeat(k);
        format!("{open}{inside}{}", "]}".repeat(k))
    };
    let line = r#"{"type":"LineString","coordinates":0}"#;
    assert!(error(name, within(line).as_bytes()).contains("bad coordinates"));
    // the members that say what the coordinates are come after them, or not
    let points = vec!["[1,2]"; n].join(",");
    for text in [
        format!(r#"{{"coordinates":[{points}],"type":"LineString"}}"#),
        within(&format!(
            r#"{{"coordinates":[{}],"type":"MultiLineString"}}"#,
            vec!["[[1,2]]"; n].join(",")
        )),
        format!(
            r#"{{"features":[{}]}}"#,
            vec![r#"{"type":"LineString","coordinates":[[1,2]]}"#; n].join(",")
        ),
    ] {
        let traces = read(name, &text);
        assert_eq!(traces.iter().map(|t| t.points.len()).sum::<usize>(), n);
    }
    for bad in [
        "\"", "\\", "\"\\", "\\u", "-", "1", "1e", "[]", "{}", "[1,", ",", "\u{e9}",
    ] {
        for before in ["", "[", "\"", r#"{"type":"#] {
            let text = format!("{before}{}", bad.repeat(n));
            let _ = traces_from_bytes(name, text.as_bytes());
        }
    }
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

#[test]
fn geojson_lines() {
    let (traces, note) = traces_from_bytes_with_note("A.GeoJSON", GEOJSON.as_bytes()).unwrap();
    let line: &[(f64, f64)] = &[(-23.5, -46.6), (-23.6, -46.7)];
    assert_eq!(
        told(&traces),
        [
            ("ida \u{e9} \u{1f697} \"volta\"/", line),
            ("2", &[(2.0, 1.0), (4.0, 3.0)]),
            ("2/2", &[(6.0, 5.0)]),
            ("7", &[(8.0, 7.0)]),
            ("7/2", &[(10.0, 9.0)]),
            ("4", &[(12.0, 11.0)]),
        ]
    );
    let note = note.unwrap();
    assert_eq!(
        note,
        "3 geometry(ies) of A.GeoJSON other than lines are left out."
    );
    assert_eq!(
        read("a.json", &format!("\u{feff}{GEOJSON}")),
        traces,
        "with a byte order mark"
    );

    // a feature and a geometry alone
    let line = r#"{"type":"LineString","coordinates":[[1,2]]}"#;
    let feature = format!(r#"{{"type":"Feature","id":"x","geometry":{line}}}"#);
    for (text, id) in [(line, "1"), (&*feature, "x")] {
        let (traces, note) = traces_from_bytes_with_note("a.json", text.as_bytes()).unwrap();
        assert_eq!(told(&traces), [(id, &[(2.0, 1.0)][..])]);
        assert_eq!(note, None);
    }
}

#[test]
fn geojson_ids() {
    let ids = |features: &[(&str, &str)]| -> Vec<String> {
        let feature = |(own, properties): &(&str, &str)| {
            format!(
                r#"{{"type":"Feature",{own}"properties":{{{properties}}},
                "geometry":{{"type":"LineString","coordinates":[[1,2]]}}}}"#
            )
        };
        let all: Vec<String> = features.iter().map(feature).collect();
        let traces = read("a.json", &format!(r#"{{"features":[{}]}}"#, all.join(",")));
        traces.into_iter().map(|t| t.id).collect()
    };
    assert_eq!(
        ids(&[
            (r#""id":"no","#, r#""name":"a","id":"no","trace_id":"b""#),
            (r#""id":"no","#, r#""trace_id":" ","name":"a","id":9.0"#),
            (r#""id":"c","#, r#""name":"a","id":null"#),
            (r#""id":[1],"#, r#""name":"a","id":true"#),
            (r#""id":{"id":1},"#, r#""x":{"name":"a"}"#),
        ]),
        ["b", "9", "c", "a", "5"]
    );
    for (number, id) in [
        ("7", "7"),
        ("-0", "-0"),
        ("1.50", "1.5"),
        ("7e0", "7"),
        ("9007199254740993", "9007199254740993"),
        ("18446744073709551615", "18446744073709551615"),
        ("18446744073709551616", "1.8446744073709552e+19"),
        ("1e15", "1000000000000000"),
        ("9007199254740991.0", "9007199254740991"),
        ("0.00001", "0.00001"),
        ("0.000001", "1e-6"),
        ("0.1234567890123456789", "0.12345678901234568"),
    ] {
        assert_eq!(ids(&[("", &format!(r#""id":{number}"#))]), [id]);
    }
}

#[test]
fn the_crs_of_geojson() {
    let with = |crs: &str| {
        format!(r#"{{"type":"LineString","coordinates":[[500000,7400000]],"crs":{crs}}}"#)
    };
    let named = |name: &str| format!(r#"{{"type":"name","properties":{{"name":"{name}"}}}}"#);
    for name in [
        "urn:ogc:def:crs:OGC:1.3:CRS84",
        "urn:ogc:def:crs:OGC::CRS84",
        "urn:ogc:def:crs:EPSG::4326",
        "urn:ogc:def:crs:EPSG:6.9:4326",
        "http://www.opengis.net/def/crs/OGC/1.3/CRS84",
        "http:\\/\\/www.opengis.net\\/def\\/crs\\/EPSG\\/0\\/4326",
        "EPSG:4326",
        "epsg:4326",
        "OGC:CRS84",
        "CRS84",
    ] {
        let text = with(&named(name)).replace("[500000,7400000]", "[1,2]");
        assert_eq!(read("a.json", &text)[0].points, [(2.0, 1.0)]);
    }
    let null = with("null").replace("[500000,7400000]", "[1,2]");
    assert_eq!(read("a.json", &null).len(), 1);

    // what is wrong is the crs, and not the places in it
    for name in [
        "EPSG:2193",
        "urn:ogc:def:crs:EPSG:4326",
        "urn:ogc:def:crs,crs:EPSG::31985,crs:EPSG::5773",
        "SIRGAS 2000",
        "EPSG:+4674",
        "EPSG:99999999999",
        "ESRI:102033",
        "4326",
        "",
    ] {
        let shown = if name.len() > 40 { &name[..40] } else { name };
        let why = format!("the crs is '{shown}");
        error_at("a.json", &with(&named(name)), r#"{"type":"name""#, &why);
        let m = error("a.json", with(&named(name)).as_bytes());
        assert!(
            m.contains("not supported: give the lines in one of EPSG:4326 (WGS 84), 4674"),
            "{m}"
        );
    }
    let link = r#"{"type":"link","properties":{"href":"http://127.0.0.1:9/crs","type":"proj4"}}"#;
    let why = "the crs is a link, which is not followed";
    error_at("a.json", &with(link), r#"{"type":"link""#, why);
    let named_link = link.replace("href", r#"name":"EPSG:4326","href"#);
    error_at("a.json", &with(&named_link), r#"{"type":"link""#, why);
    for (crs, why) in [
        ("{ }", "the crs has no name"),
        (r#"{ "type":"name"}"#, "the crs has no name"),
        (r#" "EPSG:4326""#, "the crs is not an object"),
    ] {
        error_at("a.json", &with(crs), crs.trim_start(), why);
    }
    // that of a feature, and after the lines
    let plain = with("null").replace(r#","crs":null"#, "");
    let text = format!(r#"{{"features":[{}],"crs":null}}"#, with(link));
    error_at("a.json", &text, r#"{"type":"link""#, why);
    let text = format!(r#"{{"features":[{plain}],"crs":{link}}}"#);
    error_at("a.json", &text, r#"{"type":"link""#, why);

    // inside the document only that of all of it
    let utm = named("EPSG:31985");
    for inside in [&*utm, "null"] {
        let text = format!(r#"{{"features":[{}],"crs":{utm}}}"#, with(inside));
        assert_eq!(read("a.json", &text).len(), 1);
    }
    for (inside, whole) in [(&*utm, "null"), (&*named("EPSG:31984"), &*utm)] {
        let text = format!(r#"{{"features":[{}],"crs":{whole}}}"#, with(inside));
        error_at(
            "a.json",
            &text,
            inside,
            "is not that of the document, EPSG:",
        );
    }
}

/// The lines of a file in another system are those of the same in WGS 84.
#[test]
fn geojson_of_other_systems() {
    let want: Vec<(f64, f64)> = (0..50)
        .map(|i| (-8.05 - 0.01 * f64::from(i), -34.9 - 0.02 * f64::from(i)))
        .collect();
    let text = |code: u32, name: &str| {
        let crs = lookup(code).unwrap();
        let point = |&(lat, lon): &(f64, f64)| {
            let (x, y) = crs.apply(lon, lat);
            format!("[{x},{y},12]")
        };
        let points: Vec<String> = want.iter().map(point).collect();
        format!(
            r#"{{"type":"FeatureCollection","features":[{{"type":"Feature","properties":{{"id":"a"}},
            "geometry":{{"type":"LineString","coordinates":[{}]}}}}],
            "crs":{{"type":"name","properties":{{"name":"{name}"}}}}}}"#,
            points.join(",")
        )
    };
    for (code, name) in [
        (4326, "urn:ogc:def:crs:EPSG::4979"),
        (4674, "urn:ogc:def:crs:EPSG::4674"),
        (4674, "EPSG:4989"),
        (4618, "EPSG:4618"),
        (4225, "http://www.opengis.net/def/crs/EPSG/0/4225"),
        (31985, "urn:ogc:def:crs:EPSG::31985"),
        (31984, "EPSG:31984"),
        (32725, "EPSG:32725"),
        (29195, "EPSG:29195"),
        (22525, "EPSG:22525"),
        (5880, "EPSG:5880"),
        (3857, "epsg:3857"),
    ] {
        let traces = read("a.json", &text(code, name));
        assert_eq!((traces.len(), &*traces[0].id), (1, "a"));
        assert_eq!(traces[0].points.len(), want.len());
        for (a, b) in traces[0].points.iter().zip(&want) {
            let missed = (a.0 - b.0).abs().max((a.1 - b.1).abs());
            // the lines of SAD69 are moved by another shift than the one
            // that made these coordinates, some metres away (the places
            // themselves are tested in `elevation/crs/inverse.rs`)
            let near = match code {
                4618 | 29195 => 1e-5..2e-4,
                _ => 0.0..1e-9,
            };
            assert!(near.contains(&missed), "{name}: {a:?}, not {b:?}");
        }
    }
    // coordinates of another system than the one named
    let text = text(4674, "EPSG:31985");
    error_at(
        "a.json",
        &text,
        "[-34",
        "is not a place in EPSG:31985 (SIRGAS 2000 / UTM zone 25S)",
    );
}

#[test]
fn text_that_is_not_json() {
    for (text, at, why) in [
        ("", 1, "the text ends where a value is expected"),
        ("<VRTDataset/>", 1, "a value is expected"),
        ("[1", 3, "the text ends inside"),
        ("[1,]", 4, "a value is expected"),
        ("[1 2]", 4, "a comma or the end"),
        ("[1}", 3, "a comma or the end"),
        ("{} {}", 4, "more text after the document"),
        ("{a:1}", 2, "the name of a member"),
        (r#"{"a":1,}"#, 8, "the name of a member"),
        (r#"{"a" 1}"#, 6, "a colon"),
        (r#"{"a":}"#, 6, "a value is expected"),
        ("[tru]", 2, "a value is expected"),
        ("[truer]", 6, "a comma or the end"),
        ("[NaN]", 2, "a value is expected"),
        ("[+1]", 2, "a value is expected"),
        ("[.5]", 2, "a value is expected"),
        ("[01]", 2, "a number starts with 0"),
        ("[-]", 3, "a digit"),
        ("[1.]", 4, "a digit"),
        ("[1e+]", 5, "a digit"),
        (r#"["a]"#, 2, "a string has no end"),
        ("[\"a\nb\"]", 4, "a control character"),
        (r#"["\x"]"#, 3, "an escape of no known kind"),
        (r#"["\"#, 3, "an escape of no known kind"),
        (r#"["\u12"]"#, 3, "four hexadecimal digits"),
        (r#"["\u+123"]"#, 3, "four hexadecimal digits"),
        (r#"["\ud83d"]"#, 3, "half of a character"),
        (r#"["\ud83d\u0041"]"#, 3, "half of a character"),
        (r#"["\ude97"]"#, 3, "half of a character"),
    ] {
        let m = error("a.geojson", text.as_bytes());
        let start = format!("a.geojson: byte {at}: not JSON: ");
        assert!(m.starts_with(&start) && m.contains(why), "{text}: {m}");
    }
    let m = error("a.json", b"\xef\xbb\xbf[\"\xff\"]");
    assert!(m.contains("byte 6: the text is not UTF-8"), "{m}");
}

#[test]
fn json_that_is_no_geojson_of_lines() {
    for text in [
        "null",
        "{\"features\":[]}",
        r#"{"type":"Feature"}"#,
        r#"{"type":"Point","coordinates":"of any kind"}"#,
        r#"{"type":"LineString","coordinates":[]}"#,
        r#"{"type":"GeometryCollection"}"#,
    ] {
        assert!(
            error("a.json", text.as_bytes()).contains("there are no lines"),
            "{text}"
        );
    }
    for (text, found, why) in [
        ("[1]", "[1]", "not GeoJSON: a geometry of no known type"),
        (r#"{"a":1}"#, "{", "of no known type"),
        (r#"{"type":"Line"}"#, "{", "of no known type, 'Line'"),
        (r#"{"features":[5]}"#, "5", "of no known type"),
        (r#"{"type":"LineString"}"#, "{", "bad coordinates"),
        (
            r#"{"type":"LineString","coordinates":{}}"#,
            "{}",
            "bad coordinates",
        ),
        (
            r#"{"type":"LineString","coordinates":[[1,2],[3]]}"#,
            "[3]",
            "bad coordinates",
        ),
        (
            r#"{"type":"LineString","coordinates":[["1",2]]}"#,
            r#""1""#,
            "bad coordinates",
        ),
        (
            r#"{"type":"MultiLineString","coordinates":[[1,2]]}"#,
            "1",
            "bad coordinates",
        ),
        (
            r#"{"type":"LineString","coordinates":[[1,2],[3,95]]}"#,
            "[3",
            "[3,95] is not a place in degrees",
        ),
        (
            r#"{"type":"LineString","coordinates":[[-1e999,2]]}"#,
            "[-",
            "[-1e999,2] is not a place in degrees",
        ),
        (
            r#"{"type":"Point","id":1,"type":"LineString"}"#,
            r#""type":"L"#,
            "\"type\" is there twice",
        ),
        (
            r#"{"type":"Feature","properties":{"name":1, "name":2}}"#,
            r#""name":2"#,
            "\"name\" is there twice",
        ),
    ] {
        error_at("a.json", text, found, why);
    }
    // a member that says nothing for the type is not looked into
    let text = r#"{"type":"LineString","coordinates":[[1,2]],"geometry":5,"geometries":[
        {"type":"LineString","coordinates":0},{"type":"LineString","coordinates":[[3,4]]}],
        "x":1,"x":2}"#;
    assert_eq!(told(&read("a.json", text)), [("1", &[(2.0, 1.0)][..])]);
}

/// `features` are those of a collection: a line or a feature that has such a
/// member is itself.
#[test]
fn features_of_what_is_no_collection() {
    let others = r#""features":[{"type":"LineString","coordinates":[[50,60],[51,61]]}]"#;
    let line = r#""type":"LineString","coordinates":[[1,2],[3,4]]"#;
    let feature = format!(r#""type":"Feature","id":"a","geometry":{{{line}}}"#);
    let own = [(2.0, 1.0), (4.0, 3.0)];
    for features in [others, r#""features":[]"#, r#""features":[5]"#] {
        for (object, id) in [(line, "1"), (&feature, "a")] {
            for text in [
                format!("{{{object},{features}}}"),
                format!("{{{features},{object}}}"),
            ] {
                assert_eq!(told(&read("a.json", &text)), [(id, &own[..])], "{text}");
            }
        }
    }
    // a collection, with its type or without one
    let theirs = [(60.0, 50.0), (61.0, 51.0)];
    for kind in ["", r#""type":"FeatureCollection","#] {
        let text = format!("{{{kind}{others}}}");
        assert_eq!(told(&read("a.json", &text)), [("1", &theirs[..])]);
    }
    for kind in ["5", "null", r#""Topology""#] {
        let m = error(
            "a.json",
            format!(r#"{{"type":{kind},{others}}}"#).as_bytes(),
        );
        assert!(m.contains("a geometry of no known type"), "{m}");
    }
}

/// A name is in the id of each of its lines: few bytes of a file can ask for
/// many of ids, and there is an end to it.
#[test]
fn a_long_name_of_many_lines() {
    let text = |name: usize, n: usize| {
        let name = "x".repeat(name);
        let lines = vec!["[[1,2]]"; n].join(",");
        format!(
            r#"{{"type":"Feature","id":"{name}","geometry":{{"type":"MultiLineString","coordinates":[{lines}]}}}}"#
        )
    };
    let small = read("a.json", &text(10_000, 1_000));
    assert_eq!(small.len(), 1_000);
    assert!(small[999].id.ends_with("xx/1000") && small[999].id.len() == 10_005);
    let start = Instant::now();
    let m = error("a.json", text(100_000, 50_000).as_bytes());
    let why = format!(
        "a.json: the ids of its traces would take 4768 MB, and at most 64 are made: '{}...' is \
         too long a name for 50000 lines",
        "x".repeat(40)
    );
    assert_eq!(m, why);
    assert!(start.elapsed() < Duration::from_secs(5));
    // the same of the tracks of a GPX and of the lines given by the packages
    let track = format!(
        "<gpx><trk><name>{}</name>{}</trk></gpx>",
        "x".repeat(100_000),
        r#"<trkseg><trkpt lat="1" lon="2"/></trkseg>"#.repeat(1_000)
    );
    assert!(error("a.gpx", track.as_bytes()).contains("a.gpx: the ids of its traces would take"));
    let lines = vec![(Some("x".repeat(1 << 20)), vec![vec![(0.0, 0.0)]; 66])];
    let given = crate::unstable::traces_with_ids(lines);
    let Err(RouteError::Invalid(m)) = given else {
        panic!("{given:?}")
    };
    assert!(
        m.starts_with("'trace': the ids of its traces would take 65 MB"),
        "{m}"
    );
    // a name that two have is the id of none
    let two = vec![(Some("x".repeat(1 << 20)), vec![vec![(0.0, 0.0)]; 66]); 2];
    let ids = crate::unstable::traces_with_ids(two).unwrap();
    assert_eq!((ids[1].id.as_str(), ids[131].id.as_str()), ("1/2", "2/66"));
}

/// A text with a NUL is no XML; in JSON it may be anywhere but in an id, and
/// no message has one.
#[test]
fn files_with_a_nul() {
    let gpx = "<gpx><rte><name>a\0b</name><rtept lat=\"1\" lon=\"2\"/></rte></gpx>";
    error_at("a.gpx", gpx, "\0", "a NUL character");
    let kml = "<kml><Placemark><name><![CDATA[\0]]></name></Placemark></kml>";
    error_at("a.kml", kml, "\0", "a NUL character");
    let line = r#""geometry":{"type":"LineString","coordinates":[[1,2]]}"#;
    for own in [
        r#""id":"a\u0000""#,
        r#""properties":{"name":"\u0000b"}"#,
        r#""id":1,"properties":{"trace_id":"a\u0000b"}"#,
    ] {
        let text = format!(r#"{{"features":[{{"type":"Feature",{own},{line}}}]}}"#);
        error_at(
            "a.json",
            &text,
            r#"{"type":"F"#,
            "the id of the lines has a NUL",
        );
    }
    // of what has no lines, or in what is not the id
    let text = format!(
        r#"{{"features":[{{"type":"Feature","id":"\u0000","geometry":null}},
        {{"type":"Feature","id":"a","properties":{{"name":"\u0000"}},{line}}}]}}"#
    );
    assert_eq!(told(&read("a.json", &text)), [("a", &[(2.0, 1.0)][..])]);
    for text in [
        r#"{"type":"Line\u0000"}"#,
        r#"{"crs":{"type":"name","properties":{"name":"a\u0000"}}}"#,
    ] {
        let m = error("a.json", text.as_bytes());
        assert!(!m.contains('\0') && m.contains(r"\u0000'"), "{m}");
    }
}

/// Two values for one attribute: which is the place cannot be told.
#[test]
fn an_attribute_that_is_there_twice() {
    let text = r#"<gpx><rte><rtept lat="1" lat="80" lon="2"/></rte></gpx>"#;
    error_at(
        "a.gpx",
        text,
        "<rtept",
        "<rtept> has the attribute lat twice",
    );
    let many: String = (0..50_000).map(|k| format!(" a{k}='1'")).collect();
    let text = format!(r#"<gpx{many} a7="2"><rte/></gpx>"#);
    error_at("a.gpx", &text, "<gpx", "<gpx> has the attribute a7 twice");
}

fn csv(text: &str) -> Result<Vec<Trace>, String> {
    crate::matching::csv::csv("a.csv", text.as_bytes()).map_err(|e| match e {
        RouteError::Invalid(m) => m,
        e => panic!("{e:?}"),
    })
}

#[test]
fn points_of_csv_files() {
    let line = [(2.0, 1.0), (4.5, -3.0)];
    for text in [
        "lon,lat\n1,2\n-3,4.5\n",
        "\u{feff} lat , lon\r\n\r\n2, 1\r\n  \r\n45e-1 ,-3",
        "\"lon\",\"lat\",\"note\"\r1,2,\"a, b\"\r-3, \"4.5\" ,\"c \"\"d\"\"\n\"\r",
        // the names of the rows, as write.csv() and write.table() of R give them
        "\"\",\"lon\",\"lat\"\n\"1\",1,2\n\"2\",-3,4.5\n",
        "\"lon\",\"lat\"\n\"1\",1,2\n\"2\",-3,4.5\n",
    ] {
        assert_eq!(told(&csv(text).unwrap()), [("1", &line[..])], "{text:?}");
    }
    // the ids are the texts of the file, in the order they first appear
    let text = "lat,trace_id,lon\n1,007,2\n3,NA,4\n5,007,6\n7,\" a,\"\"b\",8\n";
    let traces = csv(text).unwrap();
    let want: [(&str, &[(f64, f64)]); 3] = [
        ("007", &[(1.0, 2.0), (5.0, 6.0)]),
        ("NA", &[(3.0, 4.0)]),
        (" a,\"b", &[(7.0, 8.0)]),
    ];
    assert_eq!(told(&traces), want);
}

#[test]
fn rows_that_are_not_as_long_as_the_header() {
    for (text, row, n, header) in [
        // a comma for a decimal point, in both, in one, and with an id
        ("lon,lat\n-46,62,-23,55\n", 1, "4 fields", 2),
        ("lon,lat\n-46,62,-23\n-46,63,-23\n", 1, "3 fields", 2),
        (
            "trace_id,lon,lat\n\"a\",-46,62,-23\n\"a\",-46,63,-23\n",
            2,
            "4 fields",
            3,
        ),
        // some rows alone
        ("lon,lat\n1,2\n1\n", 2, "1 field", 2),
        ("lon,lat\n1,2\n1,2,3\n", 2, "3 fields", 2),
        ("lon,lat\n\"1\",1,2\n3,4\n", 2, "2 fields", 2),
        ("lon,lat\n\"1\",1,2\n2,3,4\n", 2, "3 fields", 2),
        // names that no rows of R have
        ("lon,lat\n1,1,2\n2,3,4\n", 1, "3 fields", 2),
        ("lon,lat\n\"1\",1,2\n\"1\",3,4\n", 2, "3 fields", 2),
    ] {
        let why = format!("a.csv: row {row} has {n} and the header {header} fields: ");
        let m = csv(text).unwrap_err();
        assert!(m.starts_with(&why), "{text:?}: {m}");
    }
}

#[test]
fn csv_files_that_are_refused() {
    for (text, why) in [
        ("", "a.csv: there is no column 'lon'"),
        ("lon;lat\n1,5;2,5\n", "a.csv: there is no column 'lon'"),
        ("lon,Lat\n1,2\n", "a.csv: there is no column 'lat'"),
        ("lon,lat,lon\n1,2,3\n", "a.csv: there are two columns 'lon'"),
        ("lon,lat\n", "'a.csv' has no points"),
        (
            "lon,lat\n1,2\n1,\n",
            "A coordinate is missing in row 2 of 'a.csv'",
        ),
        (
            "lon,lat\nNaN,2\n",
            "A coordinate is missing in row 1 of 'a.csv'",
        ),
        (
            "lon,lat\n\"1,5\",2\n",
            "a.csv: lon \"1,5\" of row 1 is not a number",
        ),
        (
            "lon,lat\n1,x\n",
            "a.csv: lat \"x\" of row 1 is not a number",
        ),
        (
            "lon,lat\n1,90.5\n",
            "a.csv: lat \"90.5\" of row 1 is not a latitude in degrees",
        ),
        (
            "lon,lat\ninf,2\n",
            "a.csv: lon \"inf\" of row 1 is not a longitude in degrees",
        ),
        (
            "trace_id,lon,lat\n ,1,2\n",
            "The trace_id is missing in row 1 of 'a.csv'",
        ),
        ("lon,lat\n1,\"2\n", "a.csv: byte 11: a quote has no end"),
        (
            "lon,lat\n1,\"2\" 3\n",
            "a.csv: byte 15: text after the quote",
        ),
        ("lon,lat\n1,2\0\n", "a.csv: byte 12: a NUL character"),
    ] {
        let m = csv(text).unwrap_err();
        assert!(m.starts_with(why), "{text:?}: {m}");
    }
    let m = crate::matching::csv::csv("a.csv", b"lon,lat\n\xe9,2\n").unwrap_err();
    assert!(
        m.to_string().contains("byte 9: the text is not UTF-8"),
        "{m}"
    );
    // it takes the time of its length, whatever it has
    let start = Instant::now();
    for bad in [
        "\"", "\"\"", ",", "\"a\",", "\r", "\n", " ", "1,2\n", "\u{e9}",
    ] {
        for before in ["", "lon,lat\n", "lon,lat\n\""] {
            let _ = csv(&format!("{before}{}", bad.repeat(200_000)));
        }
    }
    assert!(start.elapsed() < Duration::from_secs(10));
}
