//! The JSON of `osrm_route()`: read back by a small strict reader of its
//! own, as the crate has no JSON library.

use super::*;
use crate::guidance::osrm::{osrm_route, polyline, string};
use crate::{DrivingSide, OsrmGeometry, OsrmParams};

/// A JSON value; an object keeps the order of its keys.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Json {
    Null,
    Bool(bool),
    /// The number as it is written.
    Number(String),
    Text(String),
    List(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    /// The value of a whole text; panics on anything JSON does not allow,
    /// and on a key given twice.
    pub(crate) fn read(text: &str) -> Json {
        let mut rest = text;
        let value = Json::value(&mut rest);
        assert_eq!(rest, "", "text after the value");
        value
    }

    fn eat(rest: &mut &str, token: &str) -> bool {
        rest.strip_prefix(token).map(|r| *rest = r).is_some()
    }

    fn value(rest: &mut &str) -> Json {
        for (word, value) in [
            ("null", Json::Null),
            ("true", Json::Bool(true)),
            ("false", Json::Bool(false)),
        ] {
            if Json::eat(rest, word) {
                return value;
            }
        }
        if Json::eat(rest, "[") {
            let mut list = Vec::new();
            while !Json::eat(rest, "]") {
                assert!(list.is_empty() || Json::eat(rest, ","), "{rest}");
                list.push(Json::value(rest));
            }
            return Json::List(list);
        }
        if Json::eat(rest, "{") {
            let mut object: Vec<(String, Json)> = Vec::new();
            while !Json::eat(rest, "}") {
                assert!(object.is_empty() || Json::eat(rest, ","), "{rest}");
                let key = Json::text(rest);
                assert!(object.iter().all(|(k, _)| *k != key), "{key} twice");
                assert!(Json::eat(rest, ":"), "{rest}");
                object.push((key, Json::value(rest)));
            }
            return Json::Object(object);
        }
        if rest.starts_with('"') {
            return Json::Text(Json::text(rest));
        }
        let end = rest.find([',', ']', '}']).unwrap_or(rest.len());
        let (number, after) = rest.split_at(end);
        // digits, one leading zero at most, a fraction with digits
        let digits = number.strip_prefix('-').unwrap_or(number);
        let (whole, fraction) = digits.split_once('.').unwrap_or((digits, "0"));
        for part in [whole, fraction] {
            assert!(!part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()));
        }
        assert!(whole == "0" || !whole.starts_with('0'), "{number}");
        *rest = after;
        Json::Number(number.to_string())
    }

    pub(crate) fn text(rest: &mut &str) -> String {
        assert!(Json::eat(rest, "\""), "{rest}");
        let mut out = String::new();
        loop {
            let c = rest.chars().next().expect("the end of the text");
            *rest = &rest[c.len_utf8()..];
            match c {
                '"' => return out,
                '\\' => {
                    let escaped = rest.chars().next().expect("an escape");
                    *rest = &rest[escaped.len_utf8()..];
                    out.push(match escaped {
                        '"' | '\\' | '/' => escaped,
                        'n' => '\n',
                        'r' => '\r',
                        't' => '\t',
                        'u' => {
                            let (hex, after) = rest.split_at(4);
                            *rest = after;
                            char::from_u32(u32::from_str_radix(hex, 16).unwrap()).unwrap()
                        }
                        other => panic!("\\{other}"),
                    });
                }
                c => {
                    assert!(c >= ' ', "a control character");
                    out.push(c);
                }
            }
        }
    }

    pub(crate) fn get(&self, key: &str) -> Option<&Json> {
        let Json::Object(object) = self else {
            panic!("no object: {self:?}")
        };
        object.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    /// The value at a path such as `routes.0.legs`.
    pub(crate) fn at(&self, path: &str) -> &Json {
        path.split('.').fold(self, |json, key| match json {
            Json::List(list) => &list[key.parse::<usize>().unwrap()],
            json => json.get(key).unwrap_or_else(|| panic!("no {key}")),
        })
    }

    pub(crate) fn list(&self) -> &[Json] {
        let Json::List(list) = self else {
            panic!("no list: {self:?}")
        };
        list
    }

    pub(crate) fn str(&self) -> &str {
        let Json::Text(text) = self else {
            panic!("no text: {self:?}")
        };
        text
    }

    pub(crate) fn number(&self) -> f64 {
        let Json::Number(number) = self else {
            panic!("no number: {self:?}")
        };
        number.parse().unwrap()
    }

    pub(crate) fn keys(&self) -> Vec<&str> {
        let Json::Object(object) = self else {
            panic!("no object: {self:?}")
        };
        object.iter().map(|(k, _)| k.as_str()).collect()
    }
}

fn answer(rows: &[Maneuver], geometry: OsrmGeometry) -> Json {
    let p = OsrmParams {
        geometry,
        ..Default::default()
    };
    Json::read(&osrm_route(rows, &p).unwrap())
}

/// The points `[lon, lat]` of an encoded polyline.
fn decoded(text: &str, scale: f64) -> Vec<[f64; 2]> {
    let mut values: Vec<i64> = Vec::new();
    let (mut value, mut shift) = (0i64, 0);
    for b in text.bytes() {
        let b = i64::from(b) - 63;
        value |= (b & 0x1f) << shift;
        shift += 5;
        if b < 0x20 {
            let odd = value & 1 == 1;
            values.push(if odd { !(value >> 1) } else { value >> 1 });
            (value, shift) = (0, 0);
        }
    }
    let mut at = [0i64; 2];
    let step = |d: &[i64]| {
        at = [at[0] + d[0], at[1] + d[1]];
        [at[1] as f64 / scale, at[0] as f64 / scale]
    };
    assert_eq!(values.len() % 2, 0);
    values.chunks(2).map(step).collect()
}

fn points(json: &Json) -> Vec<[f64; 2]> {
    assert_eq!(json.at("type").str(), "LineString");
    let list = json.at("coordinates").list().iter();
    list.map(|p| [p.at("0").number(), p.at("1").number()])
        .collect()
}

/// What holds of the answer of any trip, in the three formats of the lines.
fn assert_answer(rows: &[Maneuver]) {
    let geojson = answer(rows, OsrmGeometry::Geojson);
    let route = geojson.at("routes.0");
    let leg = route.at("legs.0");
    let steps = leg.at("steps").list();
    assert_eq!(steps.len(), rows.len());
    let sum = |key: &str| steps.iter().map(|s| s.at(key).number()).sum::<f64>();
    for of in [route, leg] {
        assert_eq!(of.at("distance").number(), sum("distance"));
        assert_eq!(of.at("duration").number(), sum("duration"));
        assert_eq!(of.at("weight"), of.at("duration"));
    }
    let mut joined = Vec::new();
    for (step, m) in steps.iter().zip(rows) {
        assert_eq!(step.at("distance").number(), f64::from(m.distance));
        assert_eq!(step.at("duration").number(), f64::from(m.duration));
        assert_eq!(step.at("weight"), step.at("duration"));
        assert_eq!(step.at("mode").str(), "driving");
        assert_eq!(step.at("driving_side").str(), "right");
        assert_eq!(points(step.at("geometry")), m.geometry);
        joined.extend_from_slice(&m.geometry);
        let maneuver = step.at("maneuver");
        assert_eq!(maneuver.at("type").str(), m.r#type.name());
        let modifier = maneuver.get("modifier").map(Json::str);
        assert_eq!(modifier, m.modifier.map(|w| w.name()));
        let place = [m.lon, m.lat].map(|x| Json::Number(x.to_string()));
        assert_eq!(maneuver.at("location").list(), place);
        for (key, bearing) in [
            ("bearing_before", m.bearing_before),
            ("bearing_after", m.bearing_after),
        ] {
            let written = maneuver.at(key).number();
            assert_eq!(written, f64::from(bearing.unwrap_or(0)));
        }
        let [junction] = step.at("intersections").list() else {
            panic!("one junction")
        };
        assert_eq!(junction.at("location"), maneuver.at("location"));
        let bearings = junction.at("bearings").list().iter();
        let bearings: Vec<f64> = bearings.map(Json::number).collect();
        let entry = junction.at("entry").list();
        assert_eq!(bearings.len(), entry.len());
        // the way in and the way out are ways of the junction, and the way
        // out may be entered
        let way = |key: &str| junction.get(key).map(|k| k.number() as usize);
        assert_eq!((way("in"), way("out")), (m.junction.from, m.junction.to));
        assert_eq!(way("in").is_none(), m.r#type == ManeuverType::Depart);
        assert_eq!(way("out").is_none(), m.r#type == ManeuverType::Arrive);
        if let Some(out) = way("out") {
            assert_eq!(entry[out], Json::Bool(true));
        }
    }
    joined.dedup();
    if joined.len() == 1 {
        joined.push(joined[0]);
    }
    assert_eq!(points(route.at("geometry")), joined);
    for (end, m) in [(0, &rows[0]), (1, &rows[rows.len() - 1])] {
        let waypoint = &geojson.at("waypoints").list()[end];
        assert_eq!(waypoint.keys(), ["name", "location"]);
        assert_eq!(waypoint.at("name").str(), m.name.as_deref().unwrap_or(""));
        assert_eq!(waypoint.at("location.0").number(), m.lon);
        assert_eq!(waypoint.at("location.1").number(), m.lat);
    }
    // the lines encoded are the same ones, to the last decimal place kept,
    // and nothing else changes
    for (format, scale) in [
        (OsrmGeometry::Polyline6, 1e6),
        (OsrmGeometry::Polyline, 1e5),
    ] {
        let encoded = answer(rows, format);
        let mut lines = vec![(route, encoded.at("routes.0"))];
        lines.extend(steps.iter().zip(encoded.at("routes.0.legs.0.steps").list()));
        for (plain, encoded) in lines {
            assert_eq!(plain.keys(), encoded.keys());
            let plain = points(plain.at("geometry"));
            let read = decoded(encoded.at("geometry").str(), scale);
            assert_eq!(plain.len(), read.len());
            for (a, b) in plain.iter().flatten().zip(read.iter().flatten()) {
                assert!((a - b).abs() <= 0.500_001 / scale, "{a} {b}");
            }
        }
    }
}

#[test]
fn the_answer_of_a_turn() {
    let rows = cross("residential").drive((-200.0, 0.0), (0.0, 100.0));
    assert_answer(&rows);
    // the whole of it once, as text
    let p = OsrmParams {
        geometry: OsrmGeometry::Geojson,
        driving_side: DrivingSide::Left,
    };
    let [a, b] = [rows[0].duration, rows[1].duration];
    let step = |amounts: (i32, i32), line: &str, name: &str, maneuver: &str, junction: &str| {
        format!(
            "{{\"distance\":{},\"duration\":{t},\"weight\":{t},\"geometry\":{{\"type\":\
             \"LineString\",\"coordinates\":{line}}},\"name\":\"{name}\",\"mode\":\"driving\",\
             \"driving_side\":\"left\",\"maneuver\":{{{maneuver}}},\"intersections\":\
             [{{{junction}}}]}}",
            amounts.0,
            t = amounts.1
        )
    };
    let steps = [
        step(
            (200, a),
            "[[-0.0018,0],[0,0]]",
            "Rua A",
            "\"location\":[-0.0018,0],\"bearing_before\":0,\"bearing_after\":90,\
             \"type\":\"depart\"",
            "\"location\":[-0.0018,0],\"bearings\":[90],\"entry\":[true],\"out\":0",
        ),
        step(
            (100, b),
            "[[0,0],[0,0.0009]]",
            "Rua B",
            "\"location\":[0,0],\"bearing_before\":90,\"bearing_after\":0,\
             \"type\":\"turn\",\"modifier\":\"left\"",
            "\"location\":[0,0],\"bearings\":[0,90,180,270],\
             \"entry\":[true,true,true,false],\"in\":3,\"out\":0",
        ),
        step(
            (0, 0),
            "[[0,0.0009],[0,0.0009]]",
            "Rua B",
            "\"location\":[0,0.0009],\"bearing_before\":0,\"bearing_after\":0,\
             \"type\":\"arrive\"",
            "\"location\":[0,0.0009],\"bearings\":[180],\"entry\":[true],\"in\":0",
        ),
    ];
    let expected = format!(
        "{{\"code\":\"Ok\",\"waypoints\":[{{\"name\":\"Rua A\",\"location\":[-0.0018,0]}},\
         {{\"name\":\"Rua B\",\"location\":[0,0.0009]}}],\"routes\":[{{\"distance\":300,\
         \"duration\":{t},\"weight\":{t},\"weight_name\":\"duration\",\"geometry\":{{\"type\":\
         \"LineString\",\"coordinates\":[[-0.0018,0],[0,0],[0,0.0009]]}},\"legs\":[{{\
         \"distance\":300,\"duration\":{t},\"weight\":{t},\"summary\":\"Rua A, Rua B\",\
         \"steps\":[{}]}}]}}]}}",
        steps.join(","),
        t = a + b
    );
    assert_eq!(osrm_route(&rows, &p).unwrap(), expected);
}

#[test]
fn the_answer_of_a_roundabout() {
    let t = roundabout();
    let mut way = vec![at(-80.0, 300.0)];
    way.extend(ring(-80, 180));
    way.push(at(180.0, 300.0));
    let rows = t.follow(&way);
    assert_answer(&rows);
    let exits = |rows: &[Maneuver]| -> Vec<Option<f64>> {
        let answer = answer(rows, OsrmGeometry::Polyline6);
        let steps = answer.at("routes.0.legs.0.steps").list().iter();
        steps
            .map(|s| s.at("maneuver").get("exit").map(Json::number))
            .collect()
    };
    // on the way in and on the way out
    assert_eq!(exits(&rows), [None, Some(3.0), Some(3.0), None]);
    // a trip that starts on the ring does not know, one that ends there has
    // none
    let mut way = ring(50, 180);
    way.push((-300.0, 0.0));
    let rows = t.follow(&way);
    assert_answer(&rows);
    assert_eq!(exits(&rows), [None, None, None]);
    let mut way = vec![(300.0, 0.0)];
    way.extend(ring(0, 50));
    let rows = t.follow(&way);
    assert_answer(&rows);
    assert_eq!(exits(&rows), [None, None, None]);
}

#[test]
fn the_answer_of_a_ramp() {
    let mut t = motorway();
    t.ways[1].0 = [
        ("highway", "motorway_link"),
        ("oneway", "yes"),
        ("ref", "SP-1;SP-2"),
        ("destination:ref", "BR-232; PE-15"),
        ("destination", "Centro;Boa Viagem"),
        ("junction:ref", "12A;12B"),
    ]
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .to_vec();
    let below = (450.0, -100.0);
    let way = [(-900.0, 0.0), (0.0, 0.0), (150.0, -30.0), below];
    let mut rows = t.follow(&[&way[..], &[(450.0, 400.0)]].concat());
    assert_answer(&rows);
    let ramp = |rows: &[Maneuver]| {
        let answer = answer(rows, OsrmGeometry::Polyline6);
        answer.at("routes.0.legs.0.steps.1").clone()
    };
    let step = ramp(&rows);
    assert_eq!(step.at("maneuver.type").str(), "off ramp");
    assert_eq!(step.at("name").str(), "");
    assert_eq!(step.at("ref").str(), "SP-1; SP-2");
    assert_eq!(
        step.at("destinations").str(),
        "BR-232, PE-15: Centro, Boa Viagem"
    );
    assert_eq!(step.at("exits").str(), "12A; 12B");
    // one of the two alone, and none
    rows[1].destination_ref = None;
    let places = ramp(&rows);
    assert_eq!(places.at("destinations").str(), "Centro, Boa Viagem");
    rows[1].destination_ref = rows[1].destination.take();
    let numbers = ramp(&rows);
    assert_eq!(numbers.at("destinations").str(), "Centro, Boa Viagem");
    rows[1].destination_ref = Some(" ; ".into());
    (rows[1].r#ref, rows[1].junction_ref) = (None, None);
    let bare = ramp(&rows);
    for key in ["ref", "destinations", "exits"] {
        assert_eq!(bare.get(key), None);
    }
}

#[test]
fn the_answer_of_a_trip_without_turns_and_of_none() {
    let t = cross("residential");
    let rows = t.drive((-250.0, 0.0), (-50.0, 0.0));
    assert_eq!(rows.len(), 2);
    assert_answer(&rows);
    // along nothing: a line of its point twice, and no street to name
    let rows = t.drive((-250.0, 0.0), (-250.0, 0.0));
    assert_answer(&rows);
    let still = answer(&rows, OsrmGeometry::Polyline);
    assert_eq!(still.at("routes.0.legs.0.summary").str(), "");
    assert_eq!(
        osrm_route(&[], &OsrmParams::default()).unwrap(),
        "{\"code\":\"NoRoute\",\"message\":\"No route found between points\"}"
    );
}

#[test]
fn maneuvers_that_are_not_one_trip_with_its_lines() {
    let rows = cross("residential").drive((-200.0, 0.0), (0.0, 100.0));
    let refused = |rows: &[Maneuver]| match osrm_route(rows, &OsrmParams::default()) {
        Err(RouteError::Invalid(e)) => e,
        other => panic!("{other:?}"),
    };
    let twice = [&rows[..], &rows[..]].concat();
    let mut other = rows.clone();
    other[1].pair = 1;
    let [first, turn, last] = [0, 1, 2].map(|k| rows[k].clone());
    let without = [first.clone(), last.clone()];
    let doubled = [first, turn.clone(), turn, last];
    for bad in [&rows[..1], &rows[1..], &rows[..2], &twice, &other] {
        assert!(refused(bad).contains("one pair"));
    }
    for bad in [&without[..], &doubled] {
        assert!(refused(bad).contains("one pair"));
    }
    let mut bare = rows.clone();
    bare.iter_mut().for_each(|m| m.geometry.clear());
    assert!(refused(&bare).contains("drop_geometry"));
    for lon in [f64::NAN, f64::INFINITY, 1e20, 180.1] {
        let mut nowhere = rows.clone();
        nowhere[1].lon = lon;
        assert!(refused(&nowhere).contains("degrees"), "{lon}");
    }
    let mut nowhere = rows.clone();
    nowhere[0].geometry = vec![[1e20, 0.0], [-1e20, 0.0]];
    assert!(refused(&nowhere).contains("degrees"));
    nowhere[0].geometry = vec![[0.0, 90.1]; 2];
    assert!(refused(&nowhere).contains("degrees"));
    // a line that stops short, and a maneuver that is not on its line
    let mut short = rows.clone();
    short[0].geometry.pop();
    assert!(refused(&short).contains("line of each maneuver"));
    let mut aside = rows.clone();
    aside[2].lat += 1e-7;
    assert!(refused(&aside).contains("line of each maneuver"));
}

#[test]
fn the_two_streets_of_a_summary() {
    let rows = cross("residential").drive((-200.0, 0.0), (0.0, 100.0));
    let of = |streets: &[(Option<&str>, Option<&str>, i32)]| {
        let mut all = vec![rows[0].clone()];
        all[0].distance = 0;
        for &(name, number, metres) in streets {
            let mut m = rows[1].clone();
            m.name = name.map(str::to_string);
            m.r#ref = number.map(str::to_string);
            m.distance = metres;
            all.push(m);
        }
        all.push(rows[2].clone());
        // all but the last of them along nothing
        for (k, m) in all.iter_mut().enumerate() {
            m.step = k as u32 + 1;
            if (1..streets.len()).contains(&k) {
                m.geometry = vec![[m.lon, m.lat]; 2];
            }
        }
        let answer = answer(&all, OsrmGeometry::Polyline6);
        answer.at("routes.0.legs.0.summary").str().to_string()
    };
    let (a, b, c) = (Some("A"), Some("B"), Some("C"));
    // in the order driven, a street in two parts counted whole
    let parts = [(a, None, 60), (b, None, 100), (c, None, 90), (a, None, 50)];
    assert_eq!(of(&parts), "A, B");
    // a number for a name; a street with neither is none
    let numbered = [(None, None, 900), (None, Some("BR-1"), 10), (a, None, 5)];
    assert_eq!(of(&numbered), "BR-1, A");
    // the first of equals
    assert_eq!(of(&[(a, None, 9), (b, None, 9), (c, None, 9)]), "A, B");
    assert_eq!(of(&[(b, None, 9), (b, None, 9)]), "B");
}

#[test]
fn names_are_escaped() {
    let name = "Rua \"São João\" \\ 1/2\u{1}\t\r\n\u{8}\u{1f}\u{7f} ½ 東京 \u{2028}🚗";
    let mut out = String::new();
    string(&mut out, name);
    assert_eq!(
        out,
        "\"Rua \\\"São João\\\" \\\\ 1/2\\u0001\\t\\r\\n\\u0008\\u001f\u{7f} ½ 東京 \u{2028}🚗\""
    );
    assert_eq!(Json::read(&out), Json::Text(name.into()));
    let mut rows = cross("residential").drive((-200.0, 0.0), (0.0, 100.0));
    for m in &mut rows {
        (m.name, m.r#ref) = (Some(name.into()), Some("\"\\".into()));
    }
    assert_answer(&rows);
    let answer = answer(&rows, OsrmGeometry::Polyline6);
    let step = answer.at("routes.0.legs.0.steps.1");
    assert_eq!(
        (step.at("name").str(), step.at("ref").str()),
        (name, "\"\\")
    );
}

#[test]
fn encoded_polylines() {
    let line = [[-120.2, 38.5], [-120.95, 40.7], [-126.453, 43.252]];
    let encode = |line: &[[f64; 2]], scale| polyline(line.iter().copied(), scale);
    // the example of the published algorithm
    let known = "_p~iF~ps|U_ulLnnqC_mqNvxq`@";
    assert_eq!(encode(&line, 1e5), known);
    assert_eq!(decoded(known, 1e5), line);
    let six = encode(&line, 1e6);
    assert_eq!(decoded(&six, 1e6), line);
    assert_ne!(six, known);
    // one value: -179.9832104 is "`~oia@"
    assert_eq!(encode(&[[0.0, -179.983_210_4]], 1e5), "`~oia@?");
    assert_eq!(encode(&[[0.0, 0.0], [0.0, 0.0]], 1e6), "????");
    // rounded each on its own: no error piles up along the line
    let steps: Vec<[f64; 2]> = (0..1000).map(|k| [f64::from(k) * 4e-7, 0.0]).collect();
    let last = decoded(&encode(&steps, 1e6), 1e6)[999];
    assert_eq!(last, [400e-6, 0.0]);
}

/// Every trip of many pairs of the sample; the same text whatever the
/// threads.
#[test]
fn the_answers_of_many_trips() {
    let Some(dir) = crate::sample_data::spo() else {
        return;
    };
    let build = crate::BuildOptions {
        street_names: true,
        ..Default::default()
    };
    let network = crate::build_from_dir(dir, &build).unwrap();
    let net = network.street();
    let points = scattered(net, 800);
    let texts = |n_threads| -> Vec<String> {
        let p = DrivingParams {
            n_threads,
            ..Default::default()
        };
        let all = driving_directions(net, &points[..400], &points[400..], &p).unwrap();
        all.iter()
            .map(|rows| {
                if !rows.is_empty() {
                    assert_answer(rows);
                }
                osrm_route(rows, &OsrmParams::default()).unwrap()
            })
            .collect()
    };
    let one = texts(1);
    assert!(one.iter().filter(|t| t.contains("\"Ok\"")).count() > 300);
    assert_eq!(one, texts(0));
}
