//! Tests of the AIXM reader: the Donlon 2025 sample (BSD-3-Clause, EUROCONTROL & FAA) and small
//! messages written here for each rule of the time slices, the arcs and hostile input.

use super::*;
use crate::model::Coord;

const DONLON: &[u8] = include_bytes!("../../tests/data/donlon-aixm.xml");

fn at(date: &str) -> Options {
    Options { at: crate::time::parse_text(date) }
}

fn layer<'a>(out: &'a [(Dataset, ReadReport)], name: &str) -> &'a Dataset {
    match out.iter().find(|(d, _)| d.name == name) {
        Some((d, _)) => d,
        None => panic!("no layer {name}: {:?}", out.iter().map(|(d, _)| d.name.as_str()).collect::<Vec<_>>()),
    }
}

fn said(out: &[(Dataset, ReadReport)]) -> Vec<String> {
    out.iter().flat_map(|(_, r)| r.messages.iter().map(|m| m.text.clone())).collect()
}

fn value(ds: &Dataset, row: usize, field: &str) -> Value {
    let k = ds.fields.iter().position(|f| f.name == field).unwrap_or_else(|| panic!("no field {field} in {}", ds.name));
    ds.features[row].attrs[k].clone()
}

fn row_where(ds: &Dataset, field: &str, text: &str) -> usize {
    (0..ds.features.len()).find(|&i| value(ds, i, field) == Value::Text(text.into())).unwrap_or_else(|| panic!("no {field} = {text}"))
}

fn ring(g: &Geometry) -> &[Coord] {
    match g {
        Geometry::Polygon(p) => &p[0][0],
        other => panic!("not a polygon: {other:?}"),
    }
}

fn meters_between(a: Coord, b: Coord) -> f64 {
    crate::geo::wgs84_distance_m(a, b)
}

const NS: &str = r#"xmlns:message="http://www.aixm.aero/schema/5.1.1/message" xmlns:aixm="http://www.aixm.aero/schema/5.1.1" xmlns:gml="http://www.opengis.net/gml/3.2" xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance""#;

fn message(members: &str) -> Vec<u8> {
    format!("<?xml version=\"1.0\"?>\n<message:AIXMBasicMessage {NS}>{members}</message:AIXMBasicMessage>").into_bytes()
}

fn period(begin: &str, end: Option<&str>) -> String {
    let end = match end {
        Some(e) => format!("<gml:endPosition>{e}</gml:endPosition>"),
        None => r#"<gml:endPosition indeterminatePosition="unknown"/>"#.to_string(),
    };
    format!(
        r#"<gml:validTime><gml:TimePeriod gml:id="t"><gml:beginPosition>{begin}</gml:beginPosition>{end}</gml:TimePeriod></gml:validTime>"#
    )
}

fn slice(kind: &str, interpretation: &str, seq: u32, corr: u32, valid: &str, body: &str) -> String {
    format!(
        r#"<aixm:timeSlice><aixm:{kind}TimeSlice gml:id="s">{valid}<aixm:interpretation>{interpretation}</aixm:interpretation><aixm:sequenceNumber>{seq}</aixm:sequenceNumber><aixm:correctionNumber>{corr}</aixm:correctionNumber>{body}</aixm:{kind}TimeSlice></aixm:timeSlice>"#
    )
}

fn feature(kind: &str, id: &str, slices: &[String]) -> String {
    format!(
        r#"<message:hasMember><aixm:{kind} gml:id="f"><gml:identifier codeSpace="urn:uuid:">{id}</gml:identifier>{}</aixm:{kind}></message:hasMember>"#,
        slices.concat()
    )
}

fn named_point(name: &str) -> String {
    format!(
        r#"<aixm:name>{name}</aixm:name><aixm:location><aixm:Point srsName="urn:ogc:def:crs:EPSG::4326" gml:id="g"><gml:pos>45.71 -35.17</gml:pos></aixm:Point></aixm:location>"#
    )
}

fn point(id: &str, slices: &[String]) -> String {
    feature("DesignatedPoint", id, slices)
}

fn baseline(seq: u32, corr: u32, begin: &str, end: Option<&str>, name: &str) -> String {
    slice("DesignatedPoint", "BASELINE", seq, corr, &period(begin, end), &named_point(name))
}

fn names(bytes: &[u8], date: &str) -> (Vec<Value>, Vec<String>) {
    let out = read("t.xml", bytes, &at(date)).unwrap_or_else(|e| panic!("{e}"));
    let ds = layer(&out, "t DesignatedPoint");
    ((0..ds.features.len()).map(|i| value(ds, i, "name")).collect(), said(&out))
}

// ---------------------------------------------------------------------------------------------
// The Donlon sample.
// ---------------------------------------------------------------------------------------------

#[test]
fn donlon_gives_a_layer_per_kind_and_shape_property() {
    let out = read("donlon-aixm.xml", DONLON, &at("2026-01-15")).unwrap();
    let mut got: Vec<&str> = out.iter().map(|(d, _)| d.name.as_str()).collect();
    got.sort_unstable();
    assert_eq!(
        got,
        [
            "donlon-aixm AirportHeliport ARP",
            "donlon-aixm AirportHeliport aviationBoundary",
            "donlon-aixm Airspace",
            "donlon-aixm DesignatedPoint",
            "donlon-aixm Navaid",
            "donlon-aixm RouteSegment",
            "donlon-aixm Runway",
            "donlon-aixm VerticalStructure",
        ]
    );
    let dp = layer(&out, "donlon-aixm DesignatedPoint");
    assert_eq!(dp.geometry_type, GeometryType::Point);
    assert_eq!(value(dp, 0, "designator"), Value::Text("ABOLA".into()));
    assert_eq!(value(dp, 0, "identifier"), Value::Text("9fcb360c-6933-46d6-9c85-a337202efe70".into()));
    // Latitude first in the file, longitude first here.
    assert_eq!(dp.features[0].geometry, Some(Geometry::Point(Coord::new(-35.17, 45.71))));
    let arp = layer(&out, "donlon-aixm AirportHeliport ARP");
    assert_eq!(value(arp, 0, "designator"), Value::Text("EADD".into()));
    assert_eq!(arp.features[0].geometry, Some(Geometry::Point(Coord::new(-31.94944444, 52.37166667))));
    // The elevation written on the reference point, with its unit and datum.
    assert_eq!(value(arp, 0, "elevation"), Value::Int(30));
    assert_eq!(value(arp, 0, "elevation_uom"), Value::Text("M".into()));
    assert_eq!(value(arp, 0, "verticalDatum"), Value::Text("EGM_96".into()));
    assert_eq!(layer(&out, "donlon-aixm AirportHeliport aviationBoundary").geometry_type, GeometryType::Polygon);
    // A runway has no geometry of its own: a table, its references kept as identifiers.
    let rwy = layer(&out, "donlon-aixm Runway");
    assert_eq!(rwy.geometry_type, GeometryType::None);
    assert_eq!(value(rwy, 0, "nominalLength"), Value::Int(3200));
    assert_eq!(value(rwy, 0, "associatedAirportHeliport"), Value::Text("1b54b2d6-a5ff-4e57-94c2-f4047a381c64".into()));
    assert_eq!(value(rwy, 0, "associatedAirportHeliport_title"), Value::Text("EADD DONLON/INTL.".into()));
    assert!(!said(&out).iter().any(|m| m.contains("Runway") && m.contains("no geometry")), "{:?}", said(&out));
}

#[test]
fn a_table_of_many_rows_says_nothing_of_their_shapes() {
    // Runways have no geometry of their own: a table, whose rows aren't said to lack one, however
    // many there are.
    let runway = |id: &str, name: &str| {
        feature(
            "Runway",
            id,
            &[slice(
                "Runway",
                "BASELINE",
                1,
                0,
                &period("2025-01-01T00:00:00Z", None),
                &format!("<aixm:designator>{name}</aixm:designator>"),
            )],
        )
    };
    let out =
        read("t.xml", &message(&(runway("a", "09L/27R") + &runway("b", "09R/27L") + &runway("c", "18/36"))), &at("2026-01-15")).unwrap();
    let rwy = layer(&out, "t Runway");
    assert_eq!((rwy.geometry_type, rwy.features.len()), (GeometryType::None, 3));
    assert!(said(&out).is_empty(), "{:?}", said(&out));
}

#[test]
fn the_bravo_arc_runs_clockwise_from_west_through_north_to_southeast() {
    // ASE_BRAVO_R: from its center west along a geodesic, an ArcByCenterPoint of 25 NM from
    // bearing -90 to 137 (clockwise, as the AIXM guidance reads a latitude-first system), and back.
    let out = read("donlon-aixm.xml", DONLON, &at("2026-01-15")).unwrap();
    let asp = layer(&out, "donlon-aixm Airspace");
    let i = row_where(asp, "name", "BRAVO");
    let ring = ring(asp.features[i].geometry.as_ref().unwrap());
    let center = Coord::new(-36.166666666666664, 55.2333333333333);
    let radius = 25.0 * 1852.0;
    let on_arc: Vec<Coord> = ring.iter().copied().filter(|c| (meters_between(*c, center) - radius).abs() < 1.0).collect();
    assert!(on_arc.len() > 100, "{} points on the arc", on_arc.len());
    // It passes north of the center, which a counter-clockwise arc wouldn't.
    let north = on_arc.iter().map(|c| c.y).fold(f64::MIN, f64::max);
    assert!(north > 55.64, "northernmost {north}");
    // It joins the geodesics before and after it, within the file's rounding.
    let near = |p: Coord| ring.iter().any(|c| meters_between(*c, p) < 30.0);
    assert!(near(Coord::new(-36.89437338, 55.23116373)) && near(Coord::new(-35.67411607, 54.92816351)));
    // The limits as written.
    assert_eq!(value(asp, i, "upperLimit"), Value::Int(1525));
    assert_eq!(value(asp, i, "upperLimit_uom"), Value::Text("M".into()));
    assert_eq!(value(asp, i, "upperLimitReference"), Value::Text("SFC".into()));
    assert_eq!(value(asp, i, "lowerLimitReference"), Value::Text("SFC".into()));
}

#[test]
fn the_vaardnor_circle_stays_within_a_meter_of_its_radius() {
    let out = read("donlon-aixm.xml", DONLON, &at("2026-01-15")).unwrap();
    let asp = layer(&out, "donlon-aixm Airspace");
    let i = row_where(asp, "name", "VAARDNOR");
    let ring = ring(asp.features[i].geometry.as_ref().unwrap());
    let center = Coord::new(-22.1, 52.36666667);
    assert!(ring.len() > 100);
    for c in ring {
        let d = meters_between(*c, center);
        assert!((d - 15.0 * 1852.0).abs() < 0.01, "{d}");
    }
    // And between them: each edge's middle within a meter of the circle.
    for w in ring.windows(2) {
        let (len, azimuth, _) = crate::geo::wgs84_inverse(w[0], w[1]);
        let mid = crate::geo::wgs84_direct(w[0], azimuth, len / 2.0).0;
        assert!((meters_between(mid, center) - 15.0 * 1852.0).abs() < 1.0, "{mid:?}");
    }
}

#[test]
fn an_airspace_built_from_others_is_kept_without_a_shape_and_said() {
    let out = read("donlon-aixm.xml", DONLON, &at("2026-01-15")).unwrap();
    let asp = layer(&out, "donlon-aixm Airspace");
    let i = row_where(asp, "name", "MAGNETO TMA");
    assert_eq!(asp.features[i].geometry, None);
    let notes = said(&out);
    assert!(notes.iter().any(|m| m.contains("1 airspace built from other airspace") && m.contains("contributorAirspace")), "{notes:?}");
}

#[test]
fn a_vertical_structure_gives_a_row_per_part() {
    let out = read("donlon-aixm.xml", DONLON, &at("2026-01-15")).unwrap();
    let vs = layer(&out, "donlon-aixm VerticalStructure");
    assert_eq!(vs.features.len(), 5);
    let parts: Vec<Value> = (0..5).map(|i| value(vs, i, "part_designator")).collect();
    assert_eq!(parts[0], Value::Text("OBST-EA-0002-1".into()));
    assert_eq!(parts[4], Value::Text("OBST-EA-0002-5".into()));
    assert!((0..5).all(|i| value(vs, i, "name") == Value::Text("OBST-EA-0002".into())));
    assert_eq!(value(vs, 0, "part_verticalExtent"), Value::Int(150));
    assert_eq!(value(vs, 0, "elevation"), Value::Int(264));
}

#[test]
fn a_long_route_segment_follows_its_geodesic() {
    let out = read("donlon-aixm.xml", DONLON, &at("2026-01-15")).unwrap();
    let rs = layer(&out, "donlon-aixm RouteSegment");
    let Some(Geometry::Line(parts)) = &rs.features[0].geometry else { panic!("not a line") };
    let line = &parts[0];
    let (a, b) = (Coord::new(-33.495, 44.39666667), Coord::new(-28.64166667, 47.13666667));
    assert_eq!((line[0], *line.last().unwrap()), (a, b));
    // Points every 10 km at most, each on the geodesic: the lengths along it add up.
    let whole = meters_between(a, b);
    assert!(line.len() as f64 >= (whole / GEODESIC_STEP_M).ceil());
    let along: f64 = line.windows(2).map(|w| meters_between(w[0], w[1])).sum();
    assert!((along - whole).abs() < 0.01, "{along} vs {whole}");
    assert_eq!(value(rs, 0, "upperLimit_uom"), Value::Text("FL".into()));
}

// ---------------------------------------------------------------------------------------------
// Time slices.
// ---------------------------------------------------------------------------------------------

#[test]
fn the_highest_correction_holds_and_a_tempdelta_overlays_while_in_force() {
    let temp = slice(
        "DesignatedPoint",
        "TEMPDELTA",
        1,
        0,
        &period("2026-02-01T00:00:00Z", Some("2026-03-01T00:00:00Z")),
        "<aixm:name>TEMPORARY</aixm:name>",
    );
    let bytes = message(&point(
        "a",
        &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "FIRST"), baseline(1, 1, "2025-01-01T00:00:00Z", None, "CORRECTED"), temp],
    ));
    let (got, notes) = names(&bytes, "2026-01-15");
    assert_eq!(got, [Value::Text("CORRECTED".into())]);
    assert!(notes.is_empty(), "{notes:?}");
    let out = read("t.xml", &bytes, &at("2026-02-10")).unwrap();
    let ds = layer(&out, "t DesignatedPoint");
    assert_eq!(value(ds, 0, "name"), Value::Text("TEMPORARY".into()));
    // What the change doesn't hold stays the BASELINE's.
    assert_eq!(ds.features[0].geometry, Some(Geometry::Point(Coord::new(-35.17, 45.71))));
    assert!(said(&out).iter().any(|m| m.contains("1 feature is shown with a temporary change (TEMPDELTA) in force on 2026-02-10")));
    // A period excludes its end.
    assert_eq!(names(&bytes, "2026-03-01").0, [Value::Text("CORRECTED".into())]);
}

#[test]
fn a_tempdelta_with_a_nil_property_removes_its_value() {
    let temp = slice(
        "DesignatedPoint",
        "TEMPDELTA",
        1,
        0,
        &period("2026-02-01T00:00:00Z", None),
        r#"<aixm:name xsi:nil="true" nilReason="unknown"/>"#,
    );
    let bytes = message(&point("a", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "NAMED"), temp]));
    assert_eq!(names(&bytes, "2026-02-10").0, [Value::Null]);
}

#[test]
fn a_permanent_change_takes_over_from_its_date() {
    let bytes = message(&point(
        "a",
        &[
            baseline(1, 1, "2025-01-01T00:00:00Z", Some("2026-01-01T00:00:00Z"), "BEFORE"),
            baseline(2, 0, "2026-01-01T00:00:00Z", None, "AFTER"),
        ],
    ));
    assert_eq!(names(&bytes, "2025-06-01").0, [Value::Text("BEFORE".into())]);
    assert_eq!(names(&bytes, "2026-01-01").0, [Value::Text("AFTER".into())]);
}

#[test]
fn features_left_out_at_the_date_are_counted() {
    let lifetime = r#"<aixm:featureLifetime><gml:TimePeriod gml:id="l"><gml:beginPosition>2020-01-01T00:00:00Z</gml:beginPosition><gml:endPosition>2025-12-31T00:00:00Z</gml:endPosition></gml:TimePeriod></aixm:featureLifetime>"#;
    let withdrawn = slice(
        "DesignatedPoint",
        "BASELINE",
        1,
        0,
        &period("2025-01-01T00:00:00Z", None),
        &(lifetime.to_string() + &named_point("WITHDRAWN")),
    );
    let canceled = slice("DesignatedPoint", "BASELINE", 1, 1, r#"<gml:validTime nilReason="inapplicable"/>"#, &named_point("CANCELED"));
    let delta_only = slice("DesignatedPoint", "PERMDELTA", 1, 0, &period("2025-01-01T00:00:00Z", None), "<aixm:name>DELTA</aixm:name>");
    let members = [
        point("kept", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "KEPT")]),
        point("later", &[baseline(1, 0, "2027-01-01T00:00:00Z", None, "LATER")]),
        point("withdrawn", &[withdrawn]),
        point("canceled", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "CANCELED"), canceled]),
        point("delta", &[delta_only]),
    ]
    .concat();
    let (got, notes) = names(&message(&members), "2026-01-15");
    assert_eq!(got, [Value::Text("KEPT".into())]);
    for want in [
        "1 feature not in force on 2026-01-15 00:00 UTC",
        "1 feature withdrawn by 2026-01-15 00:00 UTC",
        "1 feature whose time slices were all canceled",
        "1 feature given only as changes (PERMDELTA or TEMPDELTA)",
    ] {
        assert!(notes.iter().any(|m| m.starts_with(want)), "{want}: {notes:?}");
    }
}

#[test]
fn nothing_in_force_is_an_error_that_says_why() {
    let bytes = message(&point("later", &[baseline(1, 0, "2027-01-01T00:00:00Z", None, "LATER")]));
    let e = read("t.xml", &bytes, &at("2026-01-15")).unwrap_err().to_string();
    assert!(e.contains("not in force"), "{e}");
}

#[test]
fn a_snapshot_is_read_when_there_is_no_baseline_and_said() {
    let valid = r#"<gml:validTime><gml:TimeInstant gml:id="i"><gml:timePosition>2025-06-01T00:00:00Z</gml:timePosition></gml:TimeInstant></gml:validTime>"#;
    let snap = format!(
        r#"<aixm:timeSlice><aixm:DesignatedPointTimeSlice gml:id="s">{valid}<aixm:interpretation>SNAPSHOT</aixm:interpretation>{}</aixm:DesignatedPointTimeSlice></aixm:timeSlice>"#,
        named_point("SNAP")
    );
    let (got, notes) = names(&message(&point("s", &[snap])), "2026-01-15");
    assert_eq!(got, [Value::Text("SNAP".into())]);
    assert!(notes.iter().any(|m| m.contains("SNAPSHOT")), "{notes:?}");
}

#[test]
fn a_clean_message_says_nothing() {
    let bytes = message(&point("a", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "CLEAN")]));
    let (got, notes) = names(&bytes, "2026-01-15");
    assert_eq!(got.len(), 1);
    assert!(notes.is_empty(), "{notes:?}");
}

#[test]
fn a_feature_split_across_members_is_put_together() {
    let temp = slice("DesignatedPoint", "TEMPDELTA", 1, 0, &period("2026-01-01T00:00:00Z", None), "<aixm:name>LATER MEMBER</aixm:name>");
    let members = point("a", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "FIRST MEMBER")]) + &point("a", &[temp]);
    assert_eq!(names(&message(&members), "2026-01-15").0, [Value::Text("LATER MEMBER".into())]);
}

// ---------------------------------------------------------------------------------------------
// Geometry.
// ---------------------------------------------------------------------------------------------

/// An airspace whose outline is the BRAVO arc, in a latitude-first or longitude-first system.
fn arc_airspace(lat_first: bool) -> Vec<u8> {
    // In a longitude-first system angles run counter-clockwise from east.
    let (srs, start, end) =
        if lat_first { ("urn:ogc:def:crs:EPSG::4326", "-90.0", "137.0") } else { ("urn:ogc:def:crs:OGC:1.3:CRS84", "180.0", "-47.0") };
    let pos = |lat: &str, lon: &str| if lat_first { format!("{lat} {lon}") } else { format!("{lon} {lat}") };
    let (c, w, se) = (pos("55.23333333", "-36.16666667"), pos("55.23116373", "-36.89437338"), pos("54.92816351", "-35.67411607"));
    let body = format!(
        r#"<aixm:name>ARC</aixm:name><aixm:geometryComponent><aixm:AirspaceGeometryComponent gml:id="c"><aixm:operation>BASE</aixm:operation><aixm:operationSequence>1</aixm:operationSequence><aixm:theAirspaceVolume><aixm:AirspaceVolume gml:id="v"><aixm:upperLimit uom="FL">95</aixm:upperLimit><aixm:upperLimitReference>STD</aixm:upperLimitReference><aixm:horizontalProjection><aixm:Surface srsName="{srs}" gml:id="s"><gml:patches><gml:PolygonPatch><gml:exterior><gml:Ring><gml:curveMember><aixm:Curve gml:id="k"><gml:segments><gml:GeodesicString><gml:posList>{c} {w}</gml:posList></gml:GeodesicString><gml:ArcByCenterPoint numArc="1"><gml:pos>{c}</gml:pos><gml:radius uom="[nmi_i]">25.0</gml:radius><gml:startAngle uom="deg">{start}</gml:startAngle><gml:endAngle uom="deg">{end}</gml:endAngle></gml:ArcByCenterPoint><gml:GeodesicString><gml:posList>{se} {c}</gml:posList></gml:GeodesicString></gml:segments></aixm:Curve></gml:curveMember></gml:Ring></gml:exterior></gml:PolygonPatch></gml:patches></aixm:Surface></aixm:horizontalProjection></aixm:AirspaceVolume></aixm:theAirspaceVolume></aixm:AirspaceGeometryComponent></aixm:geometryComponent>"#
    );
    message(&feature("Airspace", "arc", &[slice("Airspace", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)]))
}

#[test]
fn an_arc_in_a_longitude_first_system_is_the_same_arc() {
    let shape = |lat_first| {
        let out = read("t.xml", &arc_airspace(lat_first), &at("2026-01-15")).unwrap();
        layer(&out, "t Airspace").features[0].geometry.clone().unwrap()
    };
    let (a, b) = (shape(true), shape(false));
    let (a, b) = (ring(&a), ring(&b));
    assert_eq!(a.len(), b.len());
    for (p, q) in a.iter().zip(b) {
        assert!(meters_between(*p, *q) < 0.001, "{p:?} {q:?}");
    }
    let out = read("t.xml", &arc_airspace(true), &at("2026-01-15")).unwrap();
    assert_eq!(said(&out), ["t Airspace: 1 feature has arcs or circles, drawn as points along them within a meter"]);
    let ds = layer(&out, "t Airspace");
    assert_eq!(value(ds, 0, "upperLimit"), Value::Int(95));
    assert_eq!(value(ds, 0, "upperLimit_uom"), Value::Text("FL".into()));
}

#[test]
fn an_arc_center_given_as_a_point_property_is_read() {
    let written = r#"<gml:ArcByCenterPoint numArc="1"><gml:pos>55.23333333 -36.16666667</gml:pos>"#;
    let plain = arc_airspace(true);
    let shape = |bytes: &[u8]| {
        let out = read("t.xml", bytes, &at("2026-01-15")).unwrap();
        (layer(&out, "t Airspace").features[0].geometry.clone(), said(&out))
    };
    let (want, _) = shape(&plain);
    assert!(want.is_some());
    // An AIXM or GML point (or elevated point) held by the property: its position is the center.
    for point in [
        r#"<gml:pointProperty><aixm:Point gml:id="p"><gml:pos>55.23333333 -36.16666667</gml:pos></aixm:Point></gml:pointProperty>"#,
        r#"<gml:pointProperty><aixm:ElevatedPoint gml:id="p"><gml:pos>55.23333333 -36.16666667</gml:pos></aixm:ElevatedPoint></gml:pointProperty>"#,
        r#"<gml:pointRep><gml:Point gml:id="p"><gml:pos>55.23333333 -36.16666667</gml:pos></gml:Point></gml:pointRep>"#,
    ] {
        let bytes = String::from_utf8(plain.clone()).unwrap().replace(written, &format!(r#"<gml:ArcByCenterPoint numArc="1">{point}"#));
        let (got, notes) = shape(bytes.as_bytes());
        assert_eq!(got, want, "{point}");
        assert_eq!(notes, ["t Airspace: 1 feature has arcs or circles, drawn as points along them within a meter"], "{point}");
    }
    // A point nested deeper, or one of another namespace, isn't the property's: no center.
    for point in [
        r#"<gml:pointProperty><x:w xmlns:x="urn:x"><aixm:Point gml:id="p"><gml:pos>55.23333333 -36.16666667</gml:pos></aixm:Point></x:w></gml:pointProperty>"#,
        r#"<gml:pointProperty><x:Point xmlns:x="urn:x"><gml:pos>55.23333333 -36.16666667</gml:pos></x:Point></gml:pointProperty>"#,
    ] {
        let bytes = String::from_utf8(plain.clone()).unwrap().replace(written, &format!(r#"<gml:ArcByCenterPoint numArc="1">{point}"#));
        let (got, _) = shape(bytes.as_bytes());
        assert_eq!(got, None, "{point}");
    }
}

#[test]
fn an_arc_through_three_points_passes_through_them() {
    let mut shapes = Shapes { budget: 1_000_000, pool: Pool::new(1 << 30), ..Shapes::default() };
    let mut notes = ShapeNotes::default();
    let (a, m, b) = (Coord::new(10.0, 50.0), Coord::new(10.1, 50.07), Coord::new(10.2, 50.0));
    let arc = shapes.arc_through(a, m, b, false, &mut notes);
    assert!(meters_between(arc[0], a) < 0.01 && meters_between(*arc.last().unwrap(), b) < 0.01);
    assert!(arc.iter().any(|c| meters_between(*c, m) < 5.0));
    // Bulging north, through the middle point, not around the other way.
    assert!(arc.iter().all(|c| c.y >= 49.999));
}

#[test]
fn arcs_past_the_point_allowance_are_drawn_coarser_and_said() {
    let mut shapes = Shapes { pool: Pool::new(1 << 30), ..Shapes::default() };
    let mut notes = ShapeNotes::default();
    let n = shapes.pieces(50_000.0, 180.0, &mut notes);
    assert_eq!(n, 1);
    assert!(notes.coarse);
}

#[test]
fn a_radius_in_an_unknown_unit_or_past_the_limit_is_not_drawn() {
    for (radius, uom) in [("25.0", "furlong"), ("1e9", "m"), ("-5", "m"), ("NaN", "m")] {
        let bytes = String::from_utf8(arc_airspace(true))
            .unwrap()
            .replace(r#"<gml:radius uom="[nmi_i]">25.0"#, &format!(r#"<gml:radius uom="{uom}">{radius}"#));
        let out = read("t.xml", bytes.as_bytes(), &at("2026-01-15")).unwrap();
        assert_eq!(layer(&out, "t Airspace").features[0].geometry, None, "{radius} {uom}");
        assert!(said(&out).iter().any(|m| m.contains("couldn't be read")), "{:?}", said(&out));
    }
}

#[test]
fn geometry_in_a_projected_system_is_not_read_and_said() {
    let bytes = String::from_utf8(message(&point("a", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "P")])))
        .unwrap()
        .replace("urn:ogc:def:crs:EPSG::4326", "urn:ogc:def:crs:EPSG::32633");
    let out = read("t.xml", bytes.as_bytes(), &at("2026-01-15")).unwrap();
    assert_eq!(layer(&out, "t DesignatedPoint").features[0].geometry, None);
    assert!(said(&out).iter().any(|m| m.contains("EPSG::32633")), "{:?}", said(&out));
}

#[test]
fn union_volumes_are_drawn_as_parts_and_subtractions_are_not_drawn() {
    let volume = |op: &str, seq: u32, lat: f64| {
        let ring = format!("{lat} 10 {lat} 11 {} 11 {} 10 {lat} 10", lat + 1.0, lat + 1.0);
        format!(
            r#"<aixm:geometryComponent><aixm:AirspaceGeometryComponent gml:id="c"><aixm:operation>{op}</aixm:operation><aixm:operationSequence>{seq}</aixm:operationSequence><aixm:theAirspaceVolume><aixm:AirspaceVolume gml:id="v"><aixm:horizontalProjection><aixm:Surface srsName="urn:ogc:def:crs:EPSG::4326" gml:id="s"><gml:patches><gml:PolygonPatch><gml:exterior><gml:LinearRing><gml:posList>{ring}</gml:posList></gml:LinearRing></gml:exterior></gml:PolygonPatch></gml:patches></aixm:Surface></aixm:horizontalProjection></aixm:AirspaceVolume></aixm:theAirspaceVolume></aixm:AirspaceGeometryComponent></aixm:geometryComponent>"#
        )
    };
    let airspace = |id: &str, second: &str| {
        let body = format!("<aixm:name>{id}</aixm:name>{}{}", volume("BASE", 1, 50.0), volume(second, 2, 52.0));
        feature("Airspace", id, &[slice("Airspace", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)])
    };
    let out = read("t.xml", &message(&(airspace("U", "UNION") + &airspace("S", "SUBTR"))), &at("2026-01-15")).unwrap();
    let ds = layer(&out, "t Airspace");
    let Some(Geometry::Polygon(parts)) = &ds.features[row_where(ds, "name", "U")].geometry else { panic!() };
    assert_eq!(parts.len(), 2);
    assert_eq!(ds.features[row_where(ds, "name", "S")].geometry, None);
    let notes = said(&out);
    assert!(notes.iter().any(|m| m.contains("1 airspace is drawn as the parts of its BASE and UNION volumes")), "{notes:?}");
    assert!(
        notes.iter().any(|m| m.contains("1 airspace built from other airspace or by subtraction or intersection") && m.contains("SUBTR"))
    );
}

// ---------------------------------------------------------------------------------------------
// The file.
// ---------------------------------------------------------------------------------------------

/// Whether a read takes a file for an AIXM message, by its root (one with no members is still
/// refused, for that).
fn looks_like_aixm(bytes: &[u8]) -> bool {
    !read("t.xml", bytes, &at("2026-01-15")).is_err_and(|e| e.to_string().contains("not an AIXM message"))
}

#[test]
fn aixm_is_told_by_its_root() {
    assert!(looks_like_aixm(DONLON));
    assert!(looks_like_aixm(&message("")));
    let v52 = br#"<message:AIXMBasicMessage xmlns:message="http://www.aixm.aero/schema/5.2/message"/>"#;
    assert!(looks_like_aixm(v52));
    assert!(!looks_like_aixm(br#"<core:CityModel xmlns:core="http://www.opengis.net/citygml/2.0"/>"#));
    assert!(!looks_like_aixm(br#"<wfs:FeatureCollection xmlns:wfs="http://www.opengis.net/wfs/2.0"/>"#));
    assert!(!looks_like_aixm(br#"<AIXMBasicMessage xmlns="http://example.com/other"/>"#));
}

#[test]
fn a_file_that_isnt_an_aixm_message_or_has_no_members_is_refused() {
    let e = read("t.xml", br#"<gml:FeatureCollection xmlns:gml="http://www.opengis.net/gml/3.2"/>"#, &at("2026-01-15")).unwrap_err();
    assert!(e.to_string().contains("not an AIXM message"), "{e}");
    let e = read("t.xml", &message(""), &at("2026-01-15")).unwrap_err();
    assert!(e.to_string().contains("no features"), "{e}");
}

#[test]
fn a_file_cut_short_keeps_the_members_before_and_says_so() {
    let whole = message(
        &(point("a", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "A")])
            + &point("b", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "B")])),
    );
    let cut = &whole[..whole.len() - 120];
    let out = read("t.xml", cut, &at("2026-01-15")).unwrap();
    assert_eq!(layer(&out, "t DesignatedPoint").features.len(), 1);
    assert!(said(&out).iter().any(|m| m.contains("stops being well-formed XML")), "{:?}", said(&out));
}

#[test]
fn entities_and_doctypes_are_not_expanded() {
    let doc = format!(
        "<?xml version=\"1.0\"?><!DOCTYPE x [<!ENTITY a \"AAAAAAAAAA\"><!ENTITY b \"&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;\">]><message:AIXMBasicMessage {NS}>{}{}</message:AIXMBasicMessage>",
        point("a", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "&b;")]),
        point("b", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "PLAIN")])
    );
    let out = read("t.xml", doc.as_bytes(), &at("2026-01-15")).unwrap();
    assert_eq!(names(doc.as_bytes(), "2026-01-15").0, [Value::Text("PLAIN".into())]);
    assert!(said(&out).iter().any(|m| m.contains("1 member of the message couldn't be read")), "{:?}", said(&out));
}

#[test]
fn junk_never_panics() {
    let base = String::from_utf8(DONLON.to_vec()).unwrap();
    let mut seed = 7u64;
    for _ in 0..200 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let at_byte = (seed >> 33) as usize % base.len();
        let mut bytes = base.as_bytes().to_vec();
        bytes.truncate(at_byte);
        let _ = read("t.xml", &bytes, &at("2026-01-15"));
        let mut swapped = base.as_bytes().to_vec();
        if let Some(b) = swapped.get_mut(at_byte) {
            *b = b"<>/\"=0-.9 x"[(seed as usize) % 11];
        }
        let _ = read("t.xml", &swapped, &at("2026-01-15"));
    }
}

#[test]
fn an_effective_date_is_read_from_text() {
    assert_eq!(Options::at_text("2026-01-15").unwrap(), at("2026-01-15"));
    assert!(Options::at_text("next tuesday").unwrap_err().contains("isn't a date"));
}

// ---------------------------------------------------------------------------------------------
// Bounds and counts from review.
// ---------------------------------------------------------------------------------------------

#[test]
fn a_structure_of_many_parts_and_values_stays_within_the_files_allowance() {
    let values: String = (0..2000).map(|i| format!("<aixm:p{i}>x</aixm:p{i}>")).collect();
    let parts = "<aixm:part><aixm:VerticalStructurePart gml:id=\"q\"/></aixm:part>".repeat(10_000);
    let body = format!("<aixm:name>MANY</aixm:name>{values}{parts}");
    let bytes = message(&feature(
        "VerticalStructure",
        "v",
        &[slice("VerticalStructure", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)],
    ));
    let out = read("t.xml", &bytes, &at("2026-01-15")).unwrap();
    let rows: usize = out.iter().map(|(d, _)| d.features.len()).sum();
    assert!(rows < 10_000, "{rows} rows");
    let notes = said(&out);
    assert!(notes.iter().any(|m| m.contains("the memory set aside for the read ran out holding")), "{notes:?}");
    assert!(notes.iter().any(|m| m.contains(&format!("past the first {MAX_COLUMNS} columns"))), "{notes:?}");
}

#[test]
fn kinds_past_the_layer_limit_are_counted_once_a_feature() {
    let members: String = (0..70)
        .map(|k| {
            let kind = format!("Kind{k}");
            feature(&kind, &format!("id{k}"), &[slice(&kind, "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &named_point("P"))])
        })
        .collect();
    let out = read("t.xml", &message(&members), &at("2026-01-15")).unwrap();
    assert_eq!(out.len(), MAX_LAYERS);
    let notes = said(&out);
    assert!(notes.iter().any(|m| m == &format!("6 features of kinds past the first {MAX_LAYERS} left out")), "{notes:?}");
}

#[test]
fn members_with_no_aixm_feature_are_counted() {
    let foreign = r#"<message:hasMember><ext:Thing xmlns:ext="http://example.org/ext"/></message:hasMember>"#;
    let only_link = r#"<message:hasMember xlink:href="urn:uuid:x"></message:hasMember>"#;
    let empty = "<message:hasMember></message:hasMember>";
    let members = point("a", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "A")]) + foreign + only_link + empty;
    let notes = names(&message(&members), "2026-01-15").1;
    for want in [
        "1 element of members that aren't AIXM features (another schema's) not read",
        "1 member of the message only point elsewhere (xlink:href) and weren't followed",
        "1 member of the message hold nothing",
    ] {
        assert!(notes.iter().any(|m| m == want), "{want}: {notes:?}");
    }
}

#[test]
fn an_arc_from_0_to_360_is_a_full_circle() {
    let bytes = String::from_utf8(arc_airspace(true)).unwrap().replace(
        r#"<gml:startAngle uom="deg">-90.0</gml:startAngle><gml:endAngle uom="deg">137.0</gml:endAngle>"#,
        r#"<gml:startAngle uom="deg">0</gml:startAngle><gml:endAngle uom="deg">360</gml:endAngle>"#,
    );
    let out = read("t.xml", bytes.as_bytes(), &at("2026-01-15")).unwrap();
    let ring = ring(layer(&out, "t Airspace").features[0].geometry.as_ref().unwrap());
    let center = Coord::new(-36.16666667, 55.23333333);
    let south = ring.iter().filter(|c| (meters_between(**c, center) - 46_300.0).abs() < 1.0).map(|c| c.y).fold(f64::MAX, f64::min);
    assert!(south < 54.82, "the circle reaches south of its center: {south}");
}

#[test]
fn a_ring_across_the_antimeridian_stays_continuous() {
    let body = r#"<aixm:name>PACIFIC</aixm:name><aixm:location><aixm:Point srsName="urn:ogc:def:crs:EPSG::4326" gml:id="g"><gml:pos>0 179.5</gml:pos></aixm:Point></aixm:location><aixm:extent><aixm:Surface srsName="urn:ogc:def:crs:EPSG::4326" gml:id="s"><gml:patches><gml:PolygonPatch><gml:exterior><gml:LinearRing><gml:posList>0 179 0 -179 1 -179 1 179 0 179</gml:posList></gml:LinearRing></gml:exterior></gml:PolygonPatch></gml:patches></aixm:Surface></aixm:extent>"#;
    let bytes = message(&feature("WorkArea", "w", &[slice("WorkArea", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), body)]));
    let out = read("t.xml", &bytes, &at("2026-01-15")).unwrap();
    let ds = layer(&out, "t WorkArea extent");
    let ring = ring(ds.features[0].geometry.as_ref().unwrap());
    assert!(ring.windows(2).all(|w| (w[0].x - w[1].x).abs() < 3.0), "{ring:?}");
}

// ---------------------------------------------------------------------------------------------
// From /code-review.
// ---------------------------------------------------------------------------------------------

/// An airspace of one volume, its component written as `component` around the volume.
fn one_volume(component: &str) -> Vec<u8> {
    let volume = r#"<aixm:theAirspaceVolume><aixm:AirspaceVolume gml:id="v"><aixm:horizontalProjection><aixm:Surface srsName="urn:ogc:def:crs:EPSG::4326" gml:id="s"><gml:patches><gml:PolygonPatch><gml:exterior><gml:LinearRing><gml:posList>50 10 50 11 51 11 51 10 50 10</gml:posList></gml:LinearRing></gml:exterior></gml:PolygonPatch></gml:patches></aixm:Surface></aixm:horizontalProjection></aixm:AirspaceVolume></aixm:theAirspaceVolume>"#;
    let body = format!("<aixm:name>ONE</aixm:name>{}", component.replace("VOLUME", volume));
    message(&feature("Airspace", "one", &[slice("Airspace", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)]))
}

#[test]
fn a_lone_volume_with_no_operation_is_drawn() {
    let bytes = one_volume(
        r#"<aixm:geometryComponent><aixm:AirspaceGeometryComponent gml:id="c">VOLUME</aixm:AirspaceGeometryComponent></aixm:geometryComponent>"#,
    );
    let out = read("t.xml", &bytes, &at("2026-01-15")).unwrap();
    assert!(layer(&out, "t Airspace").features[0].geometry.is_some());
    assert!(said(&out).is_empty(), "{:?}", said(&out));
}

#[test]
fn a_volume_given_by_reference_keeps_the_airspace_from_being_drawn_partly() {
    let bytes = one_volume(
        r#"<aixm:geometryComponent><aixm:AirspaceGeometryComponent gml:id="c"><aixm:operation>BASE</aixm:operation><aixm:operationSequence>1</aixm:operationSequence>VOLUME</aixm:AirspaceGeometryComponent></aixm:geometryComponent><aixm:geometryComponent xlink:href="urn:uuid:elsewhere"/>"#,
    );
    let out = read("t.xml", &bytes, &at("2026-01-15")).unwrap();
    assert_eq!(layer(&out, "t Airspace").features[0].geometry, None);
    assert!(said(&out).iter().any(|m| m.contains("a volume given by reference")), "{:?}", said(&out));
}

#[test]
fn a_border_given_by_reference_is_said_once() {
    let body = r#"<aixm:name>REF</aixm:name><aixm:extent><aixm:Surface srsName="urn:ogc:def:crs:EPSG::4326" gml:id="s"><gml:patches><gml:PolygonPatch><gml:exterior><gml:Ring><gml:curveMember xlink:href="urn:uuid:border"/></gml:Ring></gml:exterior></gml:PolygonPatch></gml:patches></aixm:Surface></aixm:extent>"#;
    let bytes = message(&feature("WorkArea", "w", &[slice("WorkArea", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), body)]));
    let notes = said(&read("t.xml", &bytes, &at("2026-01-15")).unwrap());
    assert!(notes.iter().any(|m| m.contains("1 border is given by reference")), "{notes:?}");
    assert!(!notes.iter().any(|m| m.contains("ring or surface patch was left out")), "{notes:?}");
}

#[test]
fn a_part_with_no_shape_is_counted() {
    let located = r#"<aixm:part><aixm:VerticalStructurePart gml:id="a"><aixm:designator>A</aixm:designator><aixm:horizontalProjection_location><aixm:ElevatedPoint srsName="urn:ogc:def:crs:EPSG::4326" gml:id="p"><gml:pos>47 -27</gml:pos></aixm:ElevatedPoint></aixm:horizontalProjection_location></aixm:VerticalStructurePart></aixm:part>"#;
    let bare = r#"<aixm:part><aixm:VerticalStructurePart gml:id="b"><aixm:designator>B</aixm:designator></aixm:VerticalStructurePart></aixm:part>"#;
    let body = format!("<aixm:name>VS</aixm:name>{located}{bare}");
    let bytes = message(&feature(
        "VerticalStructure",
        "v",
        &[slice("VerticalStructure", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)],
    ));
    let out = read("t.xml", &bytes, &at("2026-01-15")).unwrap();
    assert_eq!(layer(&out, "t VerticalStructure").features.len(), 2);
    assert!(said(&out).iter().any(|m| m.contains("1 feature has no geometry")), "{:?}", said(&out));
}

#[test]
fn a_layers_z_note_comes_first() {
    let bytes = String::from_utf8(message(&point("a", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "Z")])))
        .unwrap()
        .replace("<gml:pos>45.71 -35.17</gml:pos>", "<gml:pos>45.71 -35.17 12</gml:pos>")
        + "";
    let later = point("late", &[baseline(1, 0, "2030-01-01T00:00:00Z", None, "LATER")]);
    let bytes = bytes.replacen("</message:AIXMBasicMessage>", &format!("{later}</message:AIXMBasicMessage>"), 1);
    let out = read("t.xml", bytes.as_bytes(), &at("2026-01-15")).unwrap();
    let first = &out[0].1.messages;
    assert!(first.first().is_some_and(|m| m.text.contains("Z or M")), "{:?}", first.iter().map(|m| &m.text).collect::<Vec<_>>());
    assert!(first.iter().any(|m| m.text.contains("not in force")));
}

// ---------------------------------------------------------------------------------------------
// Every value kept: nested records as path columns.
// ---------------------------------------------------------------------------------------------

#[test]
fn records_are_kept_as_path_columns_numbered_alike_on_every_row() {
    let authority = |t: &str, org: &str| {
        format!(
            r#"<aixm:authority><aixm:AuthorityForNavaidEquipment gml:id="a"><aixm:type>{t}</aixm:type><aixm:theOrganisationAuthority xlink:href="urn:uuid:{org}" xlink:title="ORG {org}" xlink:type="simple"/></aixm:AuthorityForNavaidEquipment></aixm:authority>"#
        )
    };
    let note = r#"<aixm:annotation><aixm:Note gml:id="n"><aixm:purpose>REMARK</aixm:purpose><aixm:translatedNote><aixm:LinguisticNote gml:id="l"><aixm:note lang="ENG">Coverage: 250 KM</aixm:note></aixm:LinguisticNote></aixm:translatedNote></aixm:Note></aixm:annotation>"#;
    let body =
        |name: &str, auths: &str| format!("{}{auths}{note}<aixm:class xsi:nil=\"true\" nilReason=\"inapplicable\"/>", named_point(name));
    let two = slice(
        "DesignatedPoint",
        "BASELINE",
        1,
        0,
        &period("2025-01-01T00:00:00Z", None),
        &body("TWO", &(authority("OWN", "o1") + &authority("OPERATE", "o2"))),
    );
    let one = slice("DesignatedPoint", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body("ONE", &authority("OWN", "o3")));
    let bytes = message(&(point("two", &[two]) + &point("one", &[one])));
    let out = read("t.xml", &bytes, &at("2026-01-15")).unwrap();
    let ds = layer(&out, "t DesignatedPoint");
    let (two, one) = (row_where(ds, "name", "TWO"), row_where(ds, "name", "ONE"));
    let text = |row: usize, field: &str| value(ds, row, field);
    // Repeating on one row, so numbered on both.
    assert_eq!(text(two, "authority_1_type"), Value::Text("OWN".into()));
    assert_eq!(text(two, "authority_2_type"), Value::Text("OPERATE".into()));
    assert_eq!(text(two, "authority_2_theOrganisationAuthority"), Value::Text("o2".into()));
    assert_eq!(text(two, "authority_2_theOrganisationAuthority_title"), Value::Text("ORG o2".into()));
    assert_eq!(text(one, "authority_1_type"), Value::Text("OWN".into()));
    assert_eq!(text(one, "authority_2_type"), Value::Null);
    // Never repeating: no numbers. A note's language and a missing value's reason are kept.
    assert_eq!(text(one, "annotation_translatedNote_note"), Value::Text("Coverage: 250 KM".into()));
    assert_eq!(text(one, "annotation_translatedNote_note_lang"), Value::Text("ENG".into()));
    assert_eq!(text(one, "annotation_purpose"), Value::Text("REMARK".into()));
    assert_eq!(text(one, "class"), Value::Null);
    assert_eq!(text(one, "class_nilReason"), Value::Text("inapplicable".into()));
    // Nothing is left out, so nothing is said.
    assert!(said(&out).is_empty(), "{:?}", said(&out));
}

#[test]
fn donlon_keeps_every_value_of_its_features() {
    let out = read("donlon-aixm.xml", DONLON, &at("2026-01-15")).unwrap();
    let asp = layer(&out, "donlon-aixm Airspace");
    let i = row_where(asp, "name", "BRAVO");
    let has = |want: &str| {
        asp.fields.iter().enumerate().any(|(k, f)| f.name.starts_with("activation") && asp.features[i].attrs[k] == Value::Text(want.into()))
    };
    assert!(has("Activity periods to be published by NOTAM"));
    assert!(has("SHOOTING") && has("AVBL_FOR_ACTIVATION"));
    let op = asp.fields.iter().position(|f| f.name.starts_with("geometryComponent") && f.name.ends_with("operation")).unwrap();
    assert_eq!(asp.features[i].attrs[op], Value::Text("BASE".into()));
    assert_eq!(value(asp, i, "class_nilReason"), Value::Text("inapplicable".into()));
    // The route segment's start and end points, by reference.
    let rs = layer(&out, "donlon-aixm RouteSegment");
    assert!(
        rs.fields.iter().any(|f| f.name.starts_with("start_") && f.name.ends_with("pointChoice_fixDesignatedPoint")),
        "{:?}",
        rs.fields.iter().map(|f| &f.name).collect::<Vec<_>>()
    );
    // Nothing the features hold is said as not read.
    assert!(!said(&out).iter().any(|m| m.contains("not read as attributes") || m.contains("columns")), "{:?}", said(&out));
}

#[test]
fn a_light_system_gives_a_row_per_light_with_its_own_values() {
    let light = |color: &str, lat: &str| {
        format!(
            r#"<aixm:element><aixm:GroundLightingElement gml:id="e"><aixm:type>LIGHT</aixm:type><aixm:colour>{color}</aixm:colour><aixm:location><aixm:ElevatedPoint srsName="urn:ogc:def:crs:EPSG::4326" gml:id="p"><gml:pos>{lat} -32.0</gml:pos><aixm:elevation uom="M">29</aixm:elevation></aixm:ElevatedPoint></aixm:location></aixm:GroundLightingElement></aixm:element>"#
        )
    };
    let body = format!(
        "<aixm:emergencyLighting>YES</aixm:emergencyLighting>{}{}{}",
        light("WHITE", "52.1"),
        light("RED", "52.2"),
        light("GREEN", "52.3")
    );
    let bytes = message(&feature(
        "RunwayDirectionLightSystem",
        "l",
        &[slice("RunwayDirectionLightSystem", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)],
    ));
    let out = read("t.xml", &bytes, &at("2026-01-15")).unwrap();
    let ds = layer(&out, "t RunwayDirectionLightSystem");
    assert_eq!(ds.features.len(), 3);
    let colors: Vec<Value> = (0..3).map(|i| value(ds, i, "element_colour")).collect();
    assert_eq!(colors, ["WHITE", "RED", "GREEN"].map(|c| Value::Text(c.into())));
    assert!((0..3).all(|i| value(ds, i, "emergencyLighting") == Value::Text("YES".into())));
    assert_eq!(value(ds, 1, "element_location_elevation"), Value::Int(29));
    assert_eq!(ds.features[2].geometry, Some(Geometry::Point(Coord::new(-32.0, 52.3))));
    assert!(said(&out).is_empty(), "{:?}", said(&out));
}

#[test]
fn objects_nested_past_the_limit_are_counted_not_followed() {
    let open: String = (0..150).map(|i| format!("<aixm:O{i}>")).collect();
    let close: String = (0..150).rev().map(|i| format!("</aixm:O{i}>")).collect();
    let body = format!("{}<aixm:deep>{open}<aixm:leaf>x</aixm:leaf>{close}</aixm:deep>", named_point("DEEP"));
    let out = read(
        "t.xml",
        &message(&point("d", &[slice("DesignatedPoint", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)])),
        &at("2026-01-15"),
    )
    .unwrap();
    assert_eq!(layer(&out, "t DesignatedPoint").features.len(), 1);
    assert!(said(&out).iter().any(|m| m.contains("nested deeper")), "{:?}", said(&out));
}

#[test]
fn a_long_value_copied_onto_many_rows_stays_within_the_files_allowance() {
    let long = "N".repeat(1 << 20);
    let light = r#"<aixm:element><aixm:GroundLightingElement gml:id="e"><aixm:location><aixm:ElevatedPoint srsName="urn:ogc:def:crs:EPSG::4326" gml:id="p"><gml:pos>52 -32</gml:pos></aixm:ElevatedPoint></aixm:location></aixm:GroundLightingElement></aixm:element>"#;
    let body = format!("<aixm:remark>{long}</aixm:remark>{}", light.repeat(1000));
    let bytes = message(&feature(
        "RunwayDirectionLightSystem",
        "l",
        &[slice("RunwayDirectionLightSystem", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)],
    ));
    let out = read("t.xml", &bytes, &at("2026-01-15")).unwrap();
    let rows = layer(&out, "t RunwayDirectionLightSystem").features.len();
    assert!(rows < 1000, "{rows} rows of a megabyte each");
    assert!(said(&out).iter().any(|m| m.contains("the memory set aside for the read ran out holding")), "{:?}", said(&out));
}

#[test]
fn a_border_given_by_reference_is_followed_between_the_points_either_side() {
    let border = r#"<aixm:name>NORTH-SOUTH</aixm:name><aixm:border><aixm:Curve gml:id="B1" srsName="urn:ogc:def:crs:EPSG::4326"><gml:segments><gml:LineStringSegment><gml:posList>50 9 50 10.5 50 12</gml:posList></gml:LineStringSegment></gml:segments></aixm:Curve></aixm:border>"#;
    let geo = feature("GeoBorder", "border-1", &[slice("GeoBorder", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), border)]);
    let ring_xml = r#"<gml:Ring><gml:curveMember xlink:href="urn:uuid:border-1"/><gml:curveMember><aixm:Curve gml:id="c"><gml:segments><gml:LineStringSegment><gml:posList>50 11 50.5 11 50.5 10 50 10</gml:posList></gml:LineStringSegment></gml:segments></aixm:Curve></gml:curveMember></gml:Ring>"#;
    let body = format!(
        r#"<aixm:name>FOLLOWS</aixm:name><aixm:geometryComponent><aixm:AirspaceGeometryComponent gml:id="g"><aixm:operation>BASE</aixm:operation><aixm:operationSequence>1</aixm:operationSequence><aixm:theAirspaceVolume><aixm:AirspaceVolume gml:id="v"><aixm:horizontalProjection><aixm:Surface srsName="urn:ogc:def:crs:EPSG::4326" gml:id="s"><gml:patches><gml:PolygonPatch><gml:exterior>{ring_xml}</gml:exterior></gml:PolygonPatch></gml:patches></aixm:Surface></aixm:horizontalProjection></aixm:AirspaceVolume></aixm:theAirspaceVolume></aixm:AirspaceGeometryComponent></aixm:geometryComponent>"#
    );
    // The airspace comes first in the file: the border it follows is read first all the same.
    let asp = feature("Airspace", "a", &[slice("Airspace", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)]);
    let out = read("t.xml", &message(&(asp + &geo)), &at("2026-01-15")).unwrap();
    let ring = ring(layer(&out, "t Airspace").features[0].geometry.as_ref().unwrap());
    // From the point before (10, 50) along the border through its vertex at 10.5 to the next (11, 50).
    assert!(ring.iter().any(|c| (c.x - 10.5).abs() < 1e-9 && (c.y - 50.0).abs() < 1e-9), "{ring:?}");
    assert!(!ring.iter().any(|c| c.x < 9.99 || c.x > 11.01), "{ring:?}");
    assert_eq!(ring.first(), ring.last());
    let notes = said(&out);
    assert!(notes.iter().any(|m| m.contains("1 border given by reference is drawn along the GeoBorder")), "{notes:?}");
    assert!(!notes.iter().any(|m| m.contains("can't be followed") || m.contains("more than")), "{notes:?}");
}

#[test]
fn a_closed_border_is_cut_the_shorter_way_round() {
    let square = [Coord::new(0.0, 0.0), Coord::new(1.0, 0.0), Coord::new(1.0, 1.0), Coord::new(0.0, 1.0), Coord::new(0.0, 0.0)];
    let (part, off) = cut(&square, Coord::new(0.5, 0.0), Coord::new(1.0, 0.5)).unwrap();
    assert_eq!(part, [Coord::new(0.5, 0.0), Coord::new(1.0, 0.0), Coord::new(1.0, 0.5)]);
    assert!(off < 1e-6);
    let (part, _) = cut(&square, Coord::new(1.0, 0.5), Coord::new(0.5, 0.0)).unwrap();
    assert_eq!(part, [Coord::new(1.0, 0.5), Coord::new(1.0, 0.0), Coord::new(0.5, 0.0)]);
}

#[test]
fn an_faa_subscriber_file_is_read_and_its_references_name_the_features() {
    let file = r##"<?xml version="1.0" encoding="UTF-8"?>
<faa:SubscriberFile gml:id="Subscriber-0000000" AIXMVersion="AIXM5.1" SubscriberFileType="NAV" xmlns:faa="http://www.faa.gov/aixm5.1" xmlns:gml="http://www.opengis.net/gml/3.2" xmlns:aixm="http://www.aixm.aero/schema/5.1" xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
  <faa:Member>
    <aixm:Navaid gml:id="NAVAID_0000001">
      <aixm:timeSlice>
        <aixm:NavaidTimeSlice gml:id="NAVAID_TIME_SLICE_0000001">
          <gml:validTime><gml:TimePeriod gml:id="p1"><gml:beginPosition>2026-10-29T00:00:00.000-04:00</gml:beginPosition><gml:endPosition indeterminatePosition="unknown"/></gml:TimePeriod></gml:validTime>
          <aixm:interpretation>BASELINE</aixm:interpretation>
          <aixm:designator>ABC</aixm:designator>
          <aixm:location><aixm:ElevatedPoint gml:id="e1" srsName="urn:ogc:def:crs:EPSG::4326"><gml:pos>32.9 -97.0</gml:pos></aixm:ElevatedPoint></aixm:location>
          <aixm:navaidEquipment><aixm:NavaidComponent gml:id="c1"><aixm:theNavaidEquipment xlink:href="#/faa:SubscriberFile/faa:Member/aixm:TACAN%5B@gml:id='TACAN_0000001'%5D"/></aixm:NavaidComponent></aixm:navaidEquipment>
        </aixm:NavaidTimeSlice>
      </aixm:timeSlice>
    </aixm:Navaid>
  </faa:Member>
</faa:SubscriberFile>
"##;
    assert!(looks_like_aixm(file.as_bytes()));
    let out = read("NAV_AIXM.xml", file.as_bytes(), &at("2026-11-23")).unwrap();
    let ds = layer(&out, "NAV_AIXM Navaid");
    assert_eq!(value(ds, 0, "identifier"), Value::Text("NAVAID_0000001".into()));
    assert_eq!(value(ds, 0, "designator"), Value::Text("ABC".into()));
    assert_eq!(value(ds, 0, "navaidEquipment_theNavaidEquipment"), Value::Text("TACAN_0000001".into()));
    assert_eq!(ds.features[0].geometry, Some(Geometry::Point(Coord::new(-97.0, 32.9))));
    // A subscriber file not of AIXM 5 isn't taken for one.
    assert!(!looks_like_aixm(file.replace("AIXM5.1\"", "AIXM4.5\"").as_bytes()));
}

#[test]
fn many_references_to_a_long_border_stay_within_the_files_allowance() {
    let line: String = (0..5000).map(|i| format!("50 {} ", 9.0 + f64::from(i) * 0.0005)).collect();
    let border = format!(
        r#"<aixm:name>LONG</aixm:name><aixm:border><aixm:Curve gml:id="B1" srsName="urn:ogc:def:crs:EPSG::4326"><gml:segments><gml:LineStringSegment><gml:posList>{line}</gml:posList></gml:LineStringSegment></gml:segments></aixm:Curve></aixm:border>"#
    );
    let geo = feature("GeoBorder", "border-1", &[slice("GeoBorder", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &border)]);
    // Two borders named in turn: a repeated one is followed once, so each of these is a cut.
    let geo2 = geo.replace("border-1", "border-2");
    let geo = geo + &geo2;
    let refs = r#"<gml:curveMember xlink:href="urn:uuid:border-1"/><gml:curveMember xlink:href="urn:uuid:border-2"/>"#.repeat(10_000);
    let ring_xml = format!(
        r#"<gml:Ring>{refs}<gml:curveMember><aixm:Curve gml:id="c"><gml:segments><gml:LineStringSegment><gml:posList>50 11 50.5 11 50.5 10 50 10</gml:posList></gml:LineStringSegment></gml:segments></aixm:Curve></gml:curveMember></gml:Ring>"#
    );
    let body = format!(
        r#"<aixm:name>MANY</aixm:name><aixm:extent><aixm:Surface srsName="urn:ogc:def:crs:EPSG::4326" gml:id="s"><gml:patches><gml:PolygonPatch><gml:exterior>{ring_xml}</gml:exterior></gml:PolygonPatch></gml:patches></aixm:Surface></aixm:extent>"#
    );
    let area = feature("WorkArea", "w", &[slice("WorkArea", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)]);
    let out = read("t.xml", &message(&(area + &geo)), &at("2026-01-15")).unwrap();
    // 20,000 cuts of a 5,000-point border would be 100 million steps; the allowance stops them.
    assert!(said(&out).iter().any(|m| m.contains("would pass the work the file's size allows")), "{:?}", said(&out));
}

#[test]
fn a_compound_system_is_crs83_by_its_horizontal_part() {
    let with = |srs: &str, pos: &str| {
        let bytes = String::from_utf8(message(&point("a", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "P")])))
            .unwrap()
            .replace("urn:ogc:def:crs:EPSG::4326", srs)
            .replace("<gml:pos>45.71 -35.17</gml:pos>", &format!("<gml:pos>{pos}</gml:pos>"));
        let out = read("t.xml", bytes.as_bytes(), &at("2026-01-15")).unwrap();
        (layer(&out, "t DesignatedPoint").features[0].geometry.clone(), said(&out))
    };
    // CRS83 with a height: longitude first, read as WGS 84 and said, its height dropped and said.
    let (g, notes) = with("urn:ogc:def:crs,crs:OGC:1.3:CRS83,crs:EPSG::5703", "-35.17 45.71 100");
    assert_eq!(g, Some(Geometry::Point(Coord::new(-35.17, 45.71))));
    assert!(notes.iter().any(|m| m.contains("read as WGS 84 longitude/latitude")), "{notes:?}");
    // A projected horizontal part isn't CRS83 because the name ends in it.
    let (g, notes) = with("urn:ogc:def:crs,crs:EPSG::32633,crs:OGC:1.3:CRS83", "500000 5000000 100");
    assert_eq!(g, None);
    assert!(notes.iter().any(|m| m.contains("doesn't read as longitude/latitude")), "{notes:?}");
    assert!(!notes.iter().any(|m| m.contains("read as WGS 84")), "{notes:?}");
}

#[test]
fn faa_route_segments_are_drawn_between_their_points_in_nad83() {
    let point = |id: &str, lat: f64, lon: f64| {
        format!(
            r#"<faa:Member><aixm:DesignatedPoint gml:id="{id}"><aixm:timeSlice><aixm:DesignatedPointTimeSlice gml:id="t{id}"><gml:validTime><gml:TimePeriod gml:id="p{id}"><gml:beginPosition>2026-10-29T00:00:00.000-04:00</gml:beginPosition><gml:endPosition/></gml:TimePeriod></gml:validTime><aixm:interpretation>BASELINE</aixm:interpretation><aixm:designator>{id}</aixm:designator><aixm:location><aixm:Point gml:id="g{id}" srsName="urn:ogc:def:crs:OGC:1.3:CRS83"><gml:pos>{lon} {lat}</gml:pos></aixm:Point></aixm:location></aixm:DesignatedPointTimeSlice></aixm:timeSlice></aixm:DesignatedPoint></faa:Member>"#
        )
    };
    let xpath = |id: &str| format!("#/faa:SubscriberFile/faa:Member/aixm:DesignatedPoint%5B@gml:id='{id}'%5D");
    let segment = format!(
        r#"<faa:Member><aixm:RouteSegment gml:id="RS1"><aixm:timeSlice><aixm:RouteSegmentTimeSlice gml:id="tRS1"><gml:validTime><gml:TimePeriod gml:id="pRS1"><gml:beginPosition>2026-10-29T00:00:00.000-04:00</gml:beginPosition><gml:endPosition indeterminatePosition="unknown"/></gml:TimePeriod></gml:validTime><aixm:interpretation>BASELINE</aixm:interpretation><aixm:start><aixm:EnRouteSegmentPoint gml:id="s1"><aixm:pointChoice_fixDesignatedPoint xlink:href="{}"/></aixm:EnRouteSegmentPoint></aixm:start><aixm:end><aixm:EnRouteSegmentPoint gml:id="e1"><aixm:pointChoice_fixDesignatedPoint xlink:href="{}"/></aixm:EnRouteSegmentPoint></aixm:end></aixm:RouteSegmentTimeSlice></aixm:timeSlice></aixm:RouteSegment></faa:Member>"#,
        xpath("A"),
        xpath("B")
    );
    // The segment comes before the points it names.
    let file = format!(
        r#"<faa:SubscriberFile gml:id="S" AIXMVersion="AIXM5.1" xmlns:faa="http://www.faa.gov/aixm5.1" xmlns:gml="http://www.opengis.net/gml/3.2" xmlns:aixm="http://www.aixm.aero/schema/5.1" xmlns:xlink="http://www.w3.org/1999/xlink">{segment}{}{}</faa:SubscriberFile>"#,
        point("A", 32.0, -97.0),
        point("B", 33.0, -96.0)
    );
    let out = read("AWY_AIXM.xml", file.as_bytes(), &at("2026-11-23")).unwrap();
    let rs = layer(&out, "AWY_AIXM RouteSegment");
    let Some(Geometry::Line(parts)) = &rs.features[0].geometry else { panic!("{:?}", rs.features[0].geometry) };
    assert_eq!(parts[0].first(), Some(&Coord::new(-97.0, 32.0)));
    assert_eq!(parts[0].last(), Some(&Coord::new(-96.0, 33.0)));
    assert!(parts[0].len() > 10, "drawn along the geodesic");
    let notes = said(&out);
    for want in [
        "1 route segment with no curve is drawn between the points its start and end name",
        "2 geometries in a geographic system other than WGS 84",
        "2 time positions left empty (not said to be unknown) read as open",
    ] {
        assert!(notes.iter().any(|m| m.contains(want)), "{want}: {notes:?}");
    }
}

const DFS: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/dfs-airspace-aixm.xml"));

#[test]
fn dfs_airspace_follows_the_state_border_it_names() {
    let out = read("dfs-airspace-aixm.xml", DFS, &at("2026-11-23")).unwrap();
    let asp = layer(&out, "dfs-airspace-aixm Airspace");
    let i = row_where(asp, "name", "MASKIRCHEN B AREA");
    let ring = ring(asp.features[i].geometry.as_ref().unwrap());
    // From the written point at 51.0875 N 6.005 E, along the Dutch border, back to 50.92 N 6.06 E:
    // the stretch of border between them, not all of it (which runs to the North Sea).
    assert!(ring.len() > 10, "{ring:?}");
    assert!(ring.iter().all(|c| (5.8..6.3).contains(&c.x) && (50.85..51.15).contains(&c.y)), "{ring:?}");
    assert_eq!(ring.first(), ring.last());
    assert_eq!(value(asp, i, "geometryComponent_theAirspaceVolume_lowerLimit"), Value::Int(95));
    assert_eq!(value(asp, i, "lowerLimit_uom"), Value::Text("FL".into()));
    // BERLIN X is drawn from its arcs.
    assert!(asp.features[row_where(asp, "name", "BERLIN X")].geometry.is_some());
    let notes = said(&out);
    for want in ["1 border given by reference is drawn along the GeoBorder", "1 feature has arcs or circles", "SNAPSHOT"] {
        assert!(notes.iter().any(|m| m.contains(want)), "{want}: {notes:?}");
    }
    assert!(!notes.iter().any(|m| m.contains("more than 50 m")), "{notes:?}");
}

#[test]
fn a_chain_of_borders_meets_where_they_join_and_a_repeated_one_is_followed_once() {
    let geo = |id: &str, pos: &str| {
        let body = format!(
            r#"<aixm:name>{id}</aixm:name><aixm:border><aixm:Curve gml:id="c{id}" srsName="urn:ogc:def:crs:EPSG::4326"><gml:segments><gml:LineStringSegment><gml:posList>{pos}</gml:posList></gml:LineStringSegment></gml:segments></aixm:Curve></aixm:border>"#
        );
        feature("GeoBorder", id, &[slice("GeoBorder", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)])
    };
    // A runs west to east along 50 N beyond the corner at 10 E; B runs north from that corner.
    let borders = geo("south", "50 8.5 50 9 50 9.5 50 10 50 10.5") + &geo("east", "50 10 50.5 10 51 10");
    let ring_xml = r#"<gml:Ring><gml:curveMember xlink:href="urn:uuid:south"/><gml:curveMember xlink:href="urn:uuid:south"/><gml:curveMember xlink:href="urn:uuid:east"/><gml:curveMember><aixm:Curve gml:id="w"><gml:segments><gml:LineStringSegment><gml:posList>51 10 51 9 50 9</gml:posList></gml:LineStringSegment></gml:segments></aixm:Curve></gml:curveMember></gml:Ring>"#;
    let body = format!(
        r#"<aixm:name>CORNER</aixm:name><aixm:extent><aixm:Surface srsName="urn:ogc:def:crs:EPSG::4326" gml:id="s"><gml:patches><gml:PolygonPatch><gml:exterior>{ring_xml}</gml:exterior></gml:PolygonPatch></gml:patches></aixm:Surface></aixm:extent>"#
    );
    let area = feature("WorkArea", "w", &[slice("WorkArea", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)]);
    let out = read("t.xml", &message(&(area + &borders)), &at("2026-01-15")).unwrap();
    let ring = ring(layer(&out, "t WorkArea").features[0].geometry.as_ref().unwrap());
    // The square from 9 to 10 E, 50 to 51 N: south border from 9 to the corner, east border up.
    assert!(ring.iter().all(|c| (8.999..=10.001).contains(&c.x) && (49.999..=51.001).contains(&c.y)), "{ring:?}");
    let a: f64 = ring.windows(2).map(|w| (w[1].x - w[0].x) * (w[1].y + w[0].y) / 2.0).sum::<f64>().abs();
    assert!((a - 1.0).abs() < 1e-6, "area {a}: {ring:?}");
    let notes = said(&out);
    assert!(
        notes.iter().any(|m| m.contains("2 borders given by reference are drawn along the GeoBorders they name, between")),
        "{notes:?}"
    );
    assert!(!notes.iter().any(|m| m.contains("drawn whole")), "{notes:?}");
}

#[test]
fn a_ring_of_two_borders_follows_each_whole() {
    let geo = |id: &str, pos: &str| {
        let body = format!(
            r#"<aixm:name>{id}</aixm:name><aixm:border><aixm:Curve gml:id="c{id}" srsName="urn:ogc:def:crs:EPSG::4326"><gml:segments><gml:LineStringSegment><gml:posList>{pos}</gml:posList></gml:LineStringSegment></gml:segments></aixm:Curve></aixm:border>"#
        );
        feature("GeoBorder", id, &[slice("GeoBorder", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)])
    };
    // A land border from (50 N, 9 E) round by the east to (51 N, 9 E), and a coast back by the west.
    let borders = geo("land", "50 9 50 10 51 10 51 9") + &geo("coast", "50 9 50.5 8.5 51 9");
    let ring_xml = r#"<gml:Ring><gml:curveMember xlink:href="urn:uuid:land"/><gml:curveMember xlink:href="urn:uuid:coast"/></gml:Ring>"#;
    let body = format!(
        r#"<aixm:name>ISLAND</aixm:name><aixm:extent><aixm:Surface srsName="urn:ogc:def:crs:EPSG::4326" gml:id="s"><gml:patches><gml:PolygonPatch><gml:exterior>{ring_xml}</gml:exterior></gml:PolygonPatch></gml:patches></aixm:Surface></aixm:extent>"#
    );
    let area = feature("WorkArea", "w", &[slice("WorkArea", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)]);
    let out = read("t.xml", &message(&(area + &borders)), &at("2026-01-15")).unwrap();
    let ring = ring(layer(&out, "t WorkArea").features[0].geometry.as_ref().unwrap());
    let a: f64 = ring.windows(2).map(|w| (w[1].x - w[0].x) * (w[1].y + w[0].y) / 2.0).sum::<f64>().abs();
    assert!((a - 1.25).abs() < 1e-6, "area {a}: {ring:?}");
    let notes = said(&out);
    assert!(!notes.iter().any(|m| m.contains("has no geometry") || m.contains("left out")), "{notes:?}");
    assert!(notes.iter().any(|m| m.contains("2 borders given by reference are drawn whole along the GeoBorders they name")), "{notes:?}");
}

#[test]
fn a_point_named_by_its_gml_id_is_found_though_it_has_an_identifier() {
    let point = |gid: &str, uuid: &str, lat: f64| {
        format!(
            r#"<message:hasMember><aixm:DesignatedPoint gml:id="{gid}"><gml:identifier codeSpace="urn:uuid:">{uuid}</gml:identifier>{}</aixm:DesignatedPoint></message:hasMember>"#,
            slice(
                "DesignatedPoint",
                "BASELINE",
                1,
                0,
                &period("2025-01-01T00:00:00Z", None),
                &format!(
                    r#"<aixm:location><aixm:Point srsName="urn:ogc:def:crs:EPSG::4326" gml:id="g{gid}"><gml:pos>{lat} 10</gml:pos></aixm:Point></aixm:location>"#
                )
            )
        )
    };
    let body = r##"<aixm:start><aixm:EnRouteSegmentPoint gml:id="s"><aixm:pointChoice_fixDesignatedPoint xlink:href="#P1"/></aixm:EnRouteSegmentPoint></aixm:start><aixm:end><aixm:EnRouteSegmentPoint gml:id="e"><aixm:pointChoice_fixDesignatedPoint xlink:href="urn:uuid:u2"/></aixm:EnRouteSegmentPoint></aixm:end>"##;
    let seg = feature("RouteSegment", "rs", &[slice("RouteSegment", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), body)]);
    let out = read("t.xml", &message(&(seg + &point("P1", "u1", 50.0) + &point("P2", "u2", 51.0))), &at("2026-01-15")).unwrap();
    let Some(Geometry::Line(parts)) = &layer(&out, "t RouteSegment").features[0].geometry else { panic!("not drawn") };
    assert_eq!(parts[0].first(), Some(&Coord::new(10.0, 50.0)));
    assert_eq!(parts[0].last(), Some(&Coord::new(10.0, 51.0)));
}

#[test]
fn route_segments_whose_points_are_elsewhere_are_kept_as_a_table() {
    let body = r#"<aixm:length uom="NM">12</aixm:length><aixm:start><aixm:EnRouteSegmentPoint gml:id="s"><aixm:pointChoice_fixDesignatedPoint xlink:href="urn:uuid:not-here"/></aixm:EnRouteSegmentPoint></aixm:start>"#;
    let seg = feature("RouteSegment", "rs", &[slice("RouteSegment", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), body)]);
    let out = read("t.xml", &message(&seg), &at("2026-01-15")).unwrap();
    let ds = layer(&out, "t RouteSegment");
    assert_eq!(ds.geometry_type, GeometryType::None);
    assert_eq!(value(ds, 0, "length"), Value::Int(12));
    assert_eq!(value(ds, 0, "start_pointChoice_fixDesignatedPoint"), Value::Text("not-here".into()));
}

#[test]
fn a_structure_whose_parts_are_all_references_keeps_its_values() {
    let body = r#"<aixm:name>MAST</aixm:name><aixm:part xlink:href="urn:uuid:p1" xlink:title="MAST PART"/>"#;
    let vs =
        feature("VerticalStructure", "v", &[slice("VerticalStructure", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), body)]);
    let point = point("a", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "A")]);
    // A kind with nothing to draw is a table, its values kept, and nothing said of it.
    let out = read("t.xml", &message(&(vs + &point)), &at("2026-01-15")).unwrap();
    let ds = layer(&out, "t VerticalStructure");
    assert_eq!(ds.geometry_type, GeometryType::None);
    assert_eq!(value(ds, 0, "name"), Value::Text("MAST".into()));
    assert!(said(&out).is_empty(), "{:?}", said(&out));
    // With a drawn part beside it, the structure's row keeps its name and the part's link.
    let located = r#"<aixm:part><aixm:VerticalStructurePart gml:id="a"><aixm:horizontalProjection_location><aixm:ElevatedPoint srsName="urn:ogc:def:crs:EPSG::4326" gml:id="p"><gml:pos>47 -27</gml:pos></aixm:ElevatedPoint></aixm:horizontalProjection_location></aixm:VerticalStructurePart></aixm:part>"#;
    let body = format!("{body}{located}");
    let vs =
        feature("VerticalStructure", "v", &[slice("VerticalStructure", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)]);
    let out = read("t.xml", &message(&vs), &at("2026-01-15")).unwrap();
    let ds = layer(&out, "t VerticalStructure");
    assert_eq!(value(ds, 0, "name"), Value::Text("MAST".into()));
    assert_eq!(value(ds, 0, "part"), Value::Text("p1".into()));
    assert_eq!(value(ds, 0, "part_title"), Value::Text("MAST PART".into()));
}

#[test]
fn a_route_segment_end_written_in_place_says_what_its_reading_finds() {
    let end = |name: &str, lat: f64| {
        format!(
            r#"<aixm:{name}><aixm:EnRouteSegmentPoint gml:id="{name}"><aixm:pointChoice_position><aixm:Point gml:id="g{name}" srsName="urn:ogc:def:crs:OGC:1.3:CRS83"><gml:pos>-97 {lat}</gml:pos></aixm:Point></aixm:pointChoice_position></aixm:EnRouteSegmentPoint></aixm:{name}>"#
        )
    };
    let body = end("start", 32.0) + &end("end", 33.0);
    let seg = feature("RouteSegment", "rs", &[slice("RouteSegment", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)]);
    let out = read("t.xml", &message(&seg), &at("2026-01-15")).unwrap();
    let ds = layer(&out, "t RouteSegment");
    assert!(matches!(ds.features[0].geometry, Some(Geometry::Line(_))));
    assert!(said(&out).iter().any(|m| m.starts_with("2 geometries in a geographic system other than WGS 84")), "{:?}", said(&out));
    // One end good and the other in a projected system: not drawn, and each end said once.
    let bad = end("end", 33.0).replace("urn:ogc:def:crs:OGC:1.3:CRS83", "urn:ogc:def:crs:EPSG::32614");
    let body = end("start", 32.0) + &bad;
    let seg = feature("RouteSegment", "rs", &[slice("RouteSegment", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)]);
    let notes = said(&read("t.xml", &message(&seg), &at("2026-01-15")).unwrap());
    assert!(notes.iter().any(|m| m.starts_with("1 geometry in a geographic system other than WGS 84")), "{notes:?}");
    assert!(
        notes.iter().any(|m| m.starts_with("1 geometry in a coordinate system the plugin doesn't read as longitude/latitude")),
        "{notes:?}"
    );
}

#[test]
fn an_empty_object_that_says_something_is_kept() {
    let body = format!("{}<aixm:record><aixm:Thing gml:id=\"t\" xsi:nil=\"true\" nilReason=\"unknown\"/></aixm:record>", named_point("N"));
    let out = read(
        "t.xml",
        &message(&point("a", &[slice("DesignatedPoint", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)])),
        &at("2026-01-15"),
    )
    .unwrap();
    let ds = layer(&out, "t DesignatedPoint");
    assert_eq!(value(ds, 0, "record_Thing_nilReason"), Value::Text("unknown".into()));
    // One that only points elsewhere keeps its link.
    let body = format!("{}<aixm:record><aixm:Linked gml:id=\"l\" xlink:href=\"urn:uuid:abc\"/></aixm:record>", named_point("N"));
    let out = read(
        "t.xml",
        &message(&point("c", &[slice("DesignatedPoint", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)])),
        &at("2026-01-15"),
    )
    .unwrap();
    assert_eq!(value(layer(&out, "t DesignatedPoint"), 0, "record_Linked"), Value::Text("abc".into()));
    // One that links and holds values keeps both.
    let body = format!(
        "{}<aixm:record><aixm:Linked gml:id=\"l\" xlink:href=\"urn:uuid:abc\"><aixm:note>x</aixm:note></aixm:Linked></aixm:record>",
        named_point("N")
    );
    let out = read(
        "t.xml",
        &message(&point("d", &[slice("DesignatedPoint", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)])),
        &at("2026-01-15"),
    )
    .unwrap();
    let ds = layer(&out, "t DesignatedPoint");
    assert_eq!(value(ds, 0, "record_Linked"), Value::Text("abc".into()));
    assert_eq!(value(ds, 0, "record_note"), Value::Text("x".into()));
    // One carrying only XML plumbing gives no column.
    let body = format!("{}<aixm:record><aixm:Plumbing gml:id=\"q\" xlink:type=\"simple\"/></aixm:record>", named_point("N"));
    let out = read(
        "t.xml",
        &message(&point("b", &[slice("DesignatedPoint", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)])),
        &at("2026-01-15"),
    )
    .unwrap();
    assert!(!layer(&out, "t DesignatedPoint").fields.iter().any(|f| f.name.starts_with("record_Plumbing")));
}

#[test]
fn a_ring_whose_borders_cant_be_joined_within_the_allowance_isnt_drawn_and_says_why() {
    let doc = format!(
        r#"<r {NS}><gml:exterior><gml:Ring><gml:curveMember xlink:href="urn:uuid:a"/><gml:curveMember xlink:href="urn:uuid:b"/><gml:curveMember><aixm:Curve gml:id="c" srsName="urn:ogc:def:crs:EPSG::4326"><gml:segments><gml:LineStringSegment><gml:posList>51 10 51 9 50 9</gml:posList></gml:LineStringSegment></gml:segments></aixm:Curve></gml:curveMember></gml:Ring></gml:exterior></r>"#
    );
    let doc = roxmltree::Document::parse(&doc).unwrap();
    let boundary = doc.root_element().first_element_child().unwrap();
    let line = |pts: &[(f64, f64)]| pts.iter().map(|&(x, y)| Coord::new(x, y)).collect::<Vec<_>>();
    let mut shapes = Shapes { budget: 1_000_000, pool: Pool::new(1 << 30), ..Shapes::default() };
    shapes.add_border("a", [], line(&[(9.0, 50.0), (9.5, 50.0), (10.0, 50.0)]));
    shapes.add_border("b", [], line(&[(10.0, 50.0), (10.0, 50.5), (10.0, 51.0)]));
    // With room to look along both borders where they meet: drawn.
    shapes.scan_left = 1000;
    let mut notes = ShapeNotes::default();
    assert!(shapes.ring(boundary, &mut notes).is_some());
    assert_eq!((notes.followed, notes.border_allowance), (2, 0));
    // Without: not drawn, and said as past the work allowed, once: not also as a ring left out.
    let surface = format!(
        r#"<aixm:Surface {NS} gml:id="s" srsName="urn:ogc:def:crs:EPSG::4326"><gml:patches><gml:PolygonPatch>{}</gml:PolygonPatch></gml:patches></aixm:Surface>"#,
        &doc.input_text()[boundary.range()]
    );
    let surface = roxmltree::Document::parse(&surface).unwrap();
    shapes.scan_left = 4;
    let mut notes = ShapeNotes::default();
    assert!(shapes.surface(surface.root_element(), &mut notes).is_none());
    assert_eq!((notes.followed, notes.border_allowance, notes.rings_lost), (0, 1, 0));
}

// ---------------------------------------------------------------------------------------------
// From the review of PR #2819.
// ---------------------------------------------------------------------------------------------

fn snapshot_at(date: &str, name: &str) -> String {
    let valid = format!(
        r#"<gml:validTime><gml:TimeInstant gml:id="i"><gml:timePosition>{date}</gml:timePosition></gml:TimeInstant></gml:validTime>"#
    );
    format!(
        r#"<aixm:timeSlice><aixm:DesignatedPointTimeSlice gml:id="s">{valid}<aixm:interpretation>SNAPSHOT</aixm:interpretation>{}</aixm:DesignatedPointTimeSlice></aixm:timeSlice>"#,
        named_point(name)
    )
}

#[test]
fn snapshots_at_different_instants_are_all_kept() {
    let bytes = message(&point("s", &[snapshot_at("2026-01-01T00:00:00Z", "JANUARY"), snapshot_at("2026-02-01T00:00:00Z", "FEBRUARY")]));
    assert_eq!(names(&bytes, "2026-01-15").0, [Value::Text("JANUARY".into())]);
    assert_eq!(names(&bytes, "2026-02-15").0, [Value::Text("FEBRUARY".into())]);
}

#[test]
fn an_empty_valid_time_cancels_only_when_it_says_so() {
    let unknown = slice("DesignatedPoint", "BASELINE", 1, 1, r#"<gml:validTime nilReason="unknown"/>"#, &named_point("UNKNOWN"));
    let members = point("a", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "KEPT")]) + &point("b", &[unknown]);
    let (got, notes) = names(&message(&members), "2026-01-15");
    assert_eq!(got, [Value::Text("KEPT".into())]);
    assert!(notes.iter().any(|m| m.starts_with("1 time slice with no validTime of the kind it needs")), "{notes:?}");
    assert!(!notes.iter().any(|m| m.contains("canceled")), "{notes:?}");
}

#[test]
fn a_sequence_number_that_isnt_one_is_said() {
    let s = baseline(1, 0, "2025-01-01T00:00:00Z", None, "A")
        .replace("<aixm:sequenceNumber>1</aixm:sequenceNumber>", "<aixm:sequenceNumber>one</aixm:sequenceNumber>");
    let notes = names(&message(&point("a", &[s])), "2026-01-15").1;
    assert!(
        notes.iter().any(|m| m.starts_with("1 time slice with a sequence or correction number that isn't a number read as 0")),
        "{notes:?}"
    );
}

#[test]
fn features_of_two_kinds_sharing_an_identifier_are_both_read() {
    let navaid =
        feature("Navaid", "same", &[slice("Navaid", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &named_point("NAV"))]);
    let out =
        read("t.xml", &message(&(point("same", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "POINT")]) + &navaid)), &at("2026-01-15"))
            .unwrap();
    assert_eq!(layer(&out, "t DesignatedPoint").features.len(), 1);
    assert_eq!(layer(&out, "t Navaid").features.len(), 1);
}

#[test]
fn a_permdelta_changes_an_open_baseline_from_its_instant() {
    let valid = r#"<gml:validTime><gml:TimeInstant gml:id="i"><gml:timePosition>2026-02-01T00:00:00Z</gml:timePosition></gml:TimeInstant></gml:validTime>"#;
    let perm = slice("DesignatedPoint", "PERMDELTA", 2, 0, valid, "<aixm:name>RENAMED</aixm:name>");
    let bytes = message(&point("a", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "ORIGINAL"), perm]));
    assert_eq!(names(&bytes, "2026-01-15").0, [Value::Text("ORIGINAL".into())]);
    let out = read("t.xml", &bytes, &at("2026-02-01")).unwrap();
    let ds = layer(&out, "t DesignatedPoint");
    assert_eq!(value(ds, 0, "name"), Value::Text("RENAMED".into()));
    assert_eq!(ds.features[0].geometry, Some(Geometry::Point(Coord::new(-35.17, 45.71))));
}

#[test]
fn an_airspace_hole_that_cant_be_read_leaves_the_airspace_undrawn() {
    let body = r#"<aixm:name>HOLED</aixm:name><aixm:extent><aixm:Surface srsName="urn:ogc:def:crs:EPSG::4326" gml:id="s"><gml:patches><gml:PolygonPatch><gml:exterior><gml:LinearRing><gml:posList>50 9 50 11 52 11 52 9 50 9</gml:posList></gml:LinearRing></gml:exterior><gml:interior><gml:Ring><gml:curveMember xlink:href="urn:uuid:missing"/></gml:Ring></gml:interior></gml:PolygonPatch></gml:patches></aixm:Surface></aixm:extent>"#;
    let bytes = message(&feature("WorkArea", "w", &[slice("WorkArea", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), body)]));
    let out = read("t.xml", &bytes, &at("2026-01-15")).unwrap();
    assert_eq!(layer(&out, "t WorkArea").features[0].geometry, None);
    assert!(said(&out).iter().any(|m| m.contains("1 border is given by reference")), "{:?}", said(&out));
}

#[test]
fn a_border_segment_across_180_degrees_stays_whole() {
    // An edge from 179 E to 179 W, and a point at Greenwich: nowhere near it.
    let line = [Coord::new(179.0, 0.0), Coord::new(-179.0, 0.0)];
    let (.., d) = nearest_on(&line, Coord::new(0.0, 0.0)).unwrap();
    assert!(d > 19_000_000.0, "{d}");
    // And a point on it is on it.
    let (.., d) = nearest_on(&line, Coord::new(180.0, 0.0)).unwrap();
    assert!(d < 1.0, "{d}");
}

#[test]
fn a_tempdelta_replaces_extensions_within_their_namespace() {
    let ext = |ns: &str, value: &str| {
        format!(r#"<aixm:extension><x:Ext xmlns:x="urn:{ns}" gml:id="e{ns}"><x:v>{value}</x:v></x:Ext></aixm:extension>"#)
    };
    let base = slice(
        "DesignatedPoint",
        "BASELINE",
        1,
        0,
        &period("2025-01-01T00:00:00Z", None),
        &(named_point("P") + &ext("a", "A1") + &ext("b", "B1")),
    );
    let temp = slice("DesignatedPoint", "TEMPDELTA", 1, 0, &period("2026-01-01T00:00:00Z", None), &ext("a", "A2"));
    let out = read("t.xml", &message(&point("p", &[base, temp])), &at("2026-01-15")).unwrap();
    let ds = layer(&out, "t DesignatedPoint");
    let all: Vec<String> =
        (0..ds.fields.len()).filter(|&k| ds.fields[k].name.starts_with("extension")).map(|k| ds.features[0].attrs[k].to_string()).collect();
    assert!(
        all.iter().any(|v| v.contains("A2")) && all.iter().any(|v| v.contains("B1")) && !all.iter().any(|v| v.contains("A1")),
        "{all:?}"
    );
}

#[test]
fn a_route_segment_follows_its_path_type() {
    let end = |name: &str, lat: f64, lon: f64| {
        format!(
            r#"<aixm:{name}><aixm:EnRouteSegmentPoint gml:id="{name}"><aixm:pointChoice_position><aixm:Point gml:id="g{name}" srsName="urn:ogc:def:crs:EPSG::4326"><gml:pos>{lat} {lon}</gml:pos></aixm:Point></aixm:pointChoice_position></aixm:EnRouteSegmentPoint></aixm:{name}>"#
        )
    };
    let segment = |path: &str| {
        let body = format!("<aixm:pathType>{path}</aixm:pathType>{}{}", end("start", 60.0, 0.0), end("end", 60.0, 40.0));
        message(&feature("RouteSegment", "rs", &[slice("RouteSegment", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)]))
    };
    let line = |path: &str| {
        let out = read("t.xml", &segment(path), &at("2026-01-15")).unwrap();
        layer(&out, "t RouteSegment").features[0].geometry.clone()
    };
    // A rhumb line along 60 N stays on it; a geodesic between the same points bows north.
    let Some(Geometry::Line(rhl)) = line("RHL") else { panic!() };
    assert!(rhl[0].iter().all(|c| (c.y - 60.0).abs() < 1e-9));
    let Some(Geometry::Line(gds)) = line("GDS") else { panic!() };
    assert!(gds[0].iter().any(|c| c.y > 61.0));
    // A path type the plugin doesn't draw: kept without a shape, and said.
    let out = read("t.xml", &segment("OTHER"), &at("2026-01-15")).unwrap();
    assert_eq!(layer(&out, "t RouteSegment").features[0].geometry, None);
    assert!(said(&out).iter().any(|m| m.contains("1 route segment with no curve isn't drawn: its pathType")), "{:?}", said(&out));
}

#[test]
fn an_unlocated_record_beside_located_ones_is_a_row_of_its_own() {
    let light = |color: &str, at: &str| {
        format!(
            r#"<aixm:element><aixm:GroundLightingElement gml:id="e{color}"><aixm:colour>{color}</aixm:colour>{at}</aixm:GroundLightingElement></aixm:element>"#
        )
    };
    let located = r#"<aixm:location><aixm:ElevatedPoint srsName="urn:ogc:def:crs:EPSG::4326" gml:id="p"><gml:pos>52 -32</gml:pos></aixm:ElevatedPoint></aixm:location>"#;
    let body = light("RED", "") + &light("GREEN", located);
    let bytes = message(&feature(
        "RunwayDirectionLightSystem",
        "l",
        &[slice("RunwayDirectionLightSystem", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)],
    ));
    let out = read("t.xml", &bytes, &at("2026-01-15")).unwrap();
    let ds = layer(&out, "t RunwayDirectionLightSystem");
    assert_eq!(ds.features.len(), 2);
    let green = row_where(ds, "element_colour", "GREEN");
    assert!(ds.features[green].geometry.is_some());
    let red = row_where(ds, "element_colour", "RED");
    assert_eq!(ds.features[red].geometry, None);
    assert!(said(&out).iter().any(|m| m.contains("1 record with no shape")), "{:?}", said(&out));
}

#[test]
fn a_circle_past_the_point_allowance_keeps_eight_points_and_says_so() {
    let doc = format!(
        r#"<r {NS}><aixm:Curve gml:id="c" srsName="urn:ogc:def:crs:EPSG::4326"><gml:segments><gml:CircleByCenterPoint numArc="1"><gml:pos>50 10</gml:pos><gml:radius uom="km">10</gml:radius></gml:CircleByCenterPoint></gml:segments></aixm:Curve></r>"#
    );
    let doc = roxmltree::Document::parse(&doc).unwrap();
    let mut shapes = Shapes { pool: Pool::new(1 << 30), ..Shapes::default() };
    let mut notes = ShapeNotes::default();
    let Some(Geometry::Line(l)) = shapes.shape(doc.root_element().first_element_child().unwrap(), &mut notes) else { panic!("not drawn") };
    assert_eq!(l[0].len(), 9);
    assert!(notes.coarse);
}

#[test]
fn an_airspace_of_a_surface_and_a_line_isnt_merged() {
    let volume = |op: &str, seq: u32, shape: &str| {
        format!(
            r#"<aixm:geometryComponent><aixm:AirspaceGeometryComponent gml:id="c"><aixm:operation>{op}</aixm:operation><aixm:operationSequence>{seq}</aixm:operationSequence><aixm:theAirspaceVolume><aixm:AirspaceVolume gml:id="v"><aixm:horizontalProjection>{shape}</aixm:horizontalProjection></aixm:AirspaceVolume></aixm:theAirspaceVolume></aixm:AirspaceGeometryComponent></aixm:geometryComponent>"#
        )
    };
    let surface = r#"<aixm:Surface srsName="urn:ogc:def:crs:EPSG::4326" gml:id="s"><gml:patches><gml:PolygonPatch><gml:exterior><gml:LinearRing><gml:posList>50 10 50 11 51 11 51 10 50 10</gml:posList></gml:LinearRing></gml:exterior></gml:PolygonPatch></gml:patches></aixm:Surface>"#;
    let curve = r#"<aixm:Curve srsName="urn:ogc:def:crs:EPSG::4326" gml:id="k"><gml:segments><gml:LineStringSegment><gml:posList>52 10 52 11</gml:posList></gml:LineStringSegment></gml:segments></aixm:Curve>"#;
    let body = format!("<aixm:name>MIXED</aixm:name>{}{}", volume("BASE", 1, surface), volume("UNION", 2, curve));
    let out = read(
        "t.xml",
        &message(&feature("Airspace", "a", &[slice("Airspace", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)])),
        &at("2026-01-15"),
    )
    .unwrap();
    assert_eq!(layer(&out, "t Airspace").features[0].geometry, None);
    assert!(said(&out).iter().any(|m| m.contains("couldn't be read")), "{:?}", said(&out));
}

#[test]
fn an_effective_date_with_an_offset_past_a_day_is_refused() {
    assert!(Options::at_text("2026-01-15T12:00+99:99").is_err());
    assert!(Options::at_text("2026-01-15T12:00+05:30").is_ok());
}

#[test]
fn a_rhumb_line_near_a_pole_ends_at_its_points() {
    let mut shapes = Shapes { budget: 1_000_000, pool: Pool::new(1 << 30), ..Shapes::default() };
    let mut notes = ShapeNotes::default();
    let (a, b) = (Coord::new(0.0, 88.0), Coord::new(20.0, 88.0));
    let line = shapes.rhumb(a, b, &mut notes);
    assert_eq!((line.first(), line.last()), (Some(&a), Some(&b)));
    assert!(line.iter().all(|c| (c.y - 88.0).abs() < 1e-6), "{line:?}");
}

#[test]
fn a_three_point_circle_past_the_allowance_keeps_eight_points_and_says_so() {
    let mut shapes = Shapes { pool: Pool::new(1 << 30), ..Shapes::default() };
    let mut notes = ShapeNotes::default();
    let drawn = shapes.arcs_through(&[Coord::new(10.0, 50.0), Coord::new(10.1, 50.1), Coord::new(10.2, 50.0)], "Circle", &mut notes);
    assert_eq!(drawn.len(), 9);
    assert!(notes.coarse);
}

#[test]
fn an_arc_with_too_few_positions_is_drawn_through_them_and_an_empty_one_is_skipped_both_said() {
    let curve = |arc: &str| {
        format!(
            r#"<aixm:name>C</aixm:name><aixm:curveExtent><aixm:Curve srsName="urn:ogc:def:crs:EPSG::4326" gml:id="k"><gml:segments><gml:LineStringSegment><gml:posList>50 10 50 11</gml:posList></gml:LineStringSegment><gml:Arc><gml:posList>{arc}</gml:posList></gml:Arc></gml:segments></aixm:Curve></aixm:curveExtent>"#
        )
    };
    let run = |arc: &str| {
        let bytes = message(&feature(
            "RouteSegment",
            "r",
            &[slice("RouteSegment", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &curve(arc))],
        ));
        read("t.xml", &bytes, &at("2026-01-15")).unwrap()
    };
    let out = run("50 11 51 11");
    assert!(layer(&out, "t RouteSegment").features[0].geometry.is_some());
    assert!(said(&out).iter().any(|m| m.contains("1 feature has an arc or circle not given the three positions")), "{:?}", said(&out));
    let out = run("50 11 50.5 11.5 51 11");
    assert!(!said(&out).iter().any(|m| m.contains("not given the three positions")), "{:?}", said(&out));
    let out = run("");
    assert!(layer(&out, "t RouteSegment").features[0].geometry.is_some());
    let notes = said(&out);
    assert!(notes.iter().any(|m| m.contains("1 feature has an arc or circle with no positions, left out")), "{notes:?}");
    assert!(!notes.iter().any(|m| m.contains("not given the three positions") || m.contains("drawn as points along them")), "{notes:?}");
    // In a line (along a meridian), the middle one between the others: drawn straight, which is the
    // arc, and nothing said; the middle one past an end: drawn straight and said; a real arc says
    // nothing of it.
    let out = run("50 11 50.5 11 51 11");
    assert!(!said(&out).iter().any(|m| m.contains("drawn straight")), "{:?}", said(&out));
    let out = run("50 11 51 11 50.5 11");
    assert!(said(&out).iter().any(|m| m.contains("1 feature has an arc or circle drawn straight")), "{:?}", said(&out));
    let out = run("50 11 50.5 11.5 51 11");
    assert!(!said(&out).iter().any(|m| m.contains("drawn straight:") || m.contains("with no positions")), "{:?}", said(&out));
    // An Arc of five positions: all of them drawn, as an ArcString would be.
    let out = run("50 11 50.5 11.5 51 11 51.5 10.5 52 11");
    assert!(!said(&out).iter().any(|m| m.contains("not given the three positions") || m.contains("straight between")), "{:?}", said(&out));
    let Some(Geometry::Line(l)) = &layer(&out, "t RouteSegment").features[0].geometry else { panic!("not drawn") };
    assert!(l[0].last().is_some_and(|c| (c.x - 11.0).abs() < 1e-9 && (c.y - 52.0).abs() < 1e-9), "{:?}", l[0].last());
    // Of four: the last joined straight, said under its own name.
    let out = run("50 11 50.5 11.5 51 11 51.5 10.5");
    assert!(said(&out).iter().any(|m| m.contains("drawn straight between their positions (Arc)")), "{:?}", said(&out));
    // Two positions: no arc drawn, so none said.
    let out = run("50 11 51 11");
    assert!(!said(&out).iter().any(|m| m.contains("drawn as points along them")), "{:?}", said(&out));
}

#[test]
fn an_airspace_not_drawn_says_nothing_of_how_its_parts_were_drawn() {
    let volume = |op: &str, seq: u32, shape: &str| {
        format!(
            r#"<aixm:geometryComponent><aixm:AirspaceGeometryComponent gml:id="c{seq}"><aixm:operation>{op}</aixm:operation><aixm:operationSequence>{seq}</aixm:operationSequence><aixm:theAirspaceVolume><aixm:AirspaceVolume gml:id="v{seq}"><aixm:horizontalProjection>{shape}</aixm:horizontalProjection></aixm:AirspaceVolume></aixm:theAirspaceVolume></aixm:AirspaceGeometryComponent></aixm:geometryComponent>"#
        )
    };
    let circle = r#"<aixm:Surface srsName="urn:ogc:def:crs:EPSG::4326" gml:id="s1"><gml:patches><gml:PolygonPatch><gml:exterior><gml:Ring><gml:curveMember><gml:Curve gml:id="k1"><gml:segments><gml:CircleByCenterPoint numArc="1"><gml:pos>50 10</gml:pos><gml:radius uom="km">10</gml:radius></gml:CircleByCenterPoint></gml:segments></gml:Curve></gml:curveMember></gml:Ring></gml:exterior></gml:PolygonPatch></gml:patches></aixm:Surface>"#;
    let bad = r#"<aixm:Surface srsName="urn:ogc:def:crs:EPSG::4326" gml:id="s2"><gml:patches><gml:PolygonPatch><gml:exterior><gml:LinearRing><gml:posList>not numbers</gml:posList></gml:LinearRing></gml:exterior></gml:PolygonPatch></gml:patches></aixm:Surface>"#;
    let body = format!("<aixm:name>HALF</aixm:name>{}{}", volume("BASE", 1, circle), volume("UNION", 2, bad));
    let out = read(
        "t.xml",
        &message(&feature("Airspace", "a", &[slice("Airspace", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)])),
        &at("2026-01-15"),
    )
    .unwrap();
    assert_eq!(layer(&out, "t Airspace").features[0].geometry, None);
    let notes = said(&out);
    assert!(notes.iter().any(|m| m.contains("couldn't be read")), "{notes:?}");
    assert!(!notes.iter().any(|m| m.contains("arcs or circles")), "{notes:?}");
}

#[test]
fn an_empty_arc_that_is_the_whole_line_says_nothing_of_arcs() {
    let body = r#"<aixm:name>E</aixm:name><aixm:curveExtent><aixm:Curve srsName="urn:ogc:def:crs:EPSG::4326" gml:id="k"><gml:segments><gml:Arc><gml:posList></gml:posList></gml:Arc></gml:segments></aixm:Curve></aixm:curveExtent>"#;
    let bytes =
        message(&feature("RouteSegment", "r", &[slice("RouteSegment", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), body)]));
    let out = read("t.xml", &bytes, &at("2026-01-15")).unwrap();
    assert_eq!(layer(&out, "t RouteSegment").features[0].geometry, None);
    assert!(!said(&out).iter().any(|m| m.contains("arc")), "{:?}", said(&out));
}

#[test]
fn a_circle_given_more_than_three_positions_or_in_a_line_is_said() {
    let mut shapes = Shapes { budget: 1_000_000, pool: Pool::new(1 << 30), ..Shapes::default() };
    let mut notes = ShapeNotes::default();
    let c = [Coord::new(10.0, 50.0), Coord::new(10.1, 50.1), Coord::new(10.2, 50.0), Coord::new(10.1, 49.9)];
    shapes.arcs_through(&c, "Circle", &mut notes);
    assert!(notes.short_arcs && !notes.straight_arcs);
    let mut notes = ShapeNotes::default();
    shapes.arcs_through(&[Coord::new(10.0, 50.0), Coord::new(10.0, 50.2), Coord::new(10.0, 50.1)], "Arc", &mut notes);
    assert!(notes.straight_arcs && !notes.short_arcs);
    let mut notes = ShapeNotes::default();
    shapes.arcs_through(&[Coord::new(10.0, 50.0), Coord::new(10.0, 50.1), Coord::new(10.0, 50.2)], "Circle", &mut notes);
    assert!(notes.straight_arcs && !notes.short_arcs);
    let mut notes = ShapeNotes::default();
    shapes.arcs_through(&c[..3], "Circle", &mut notes);
    assert!(!notes.straight_arcs && !notes.short_arcs);
}

#[test]
fn a_small_circle_with_points_to_spare_keeps_what_it_needs() {
    let mut shapes = Shapes { budget: 1_000_000, pool: Pool::new(1 << 30), ..Shapes::default() };
    let mut notes = ShapeNotes::default();
    let n = shapes.pieces(0.5, 360.0, &mut notes);
    assert_eq!(n, 4);
    assert!(!notes.coarse);
}

#[test]
fn a_patch_left_out_for_its_hole_is_counted_beside_the_holes_reason() {
    let patch = |hole: &str| {
        format!(
            r#"<gml:PolygonPatch><gml:exterior><gml:LinearRing><gml:posList>50 9 50 11 52 11 52 9 50 9</gml:posList></gml:LinearRing></gml:exterior>{hole}</gml:PolygonPatch>"#
        )
    };
    let hole = r#"<gml:interior><gml:Ring><gml:curveMember xlink:href="urn:uuid:missing"/></gml:Ring></gml:interior>"#;
    let body = format!(
        r#"<aixm:name>TWO</aixm:name><aixm:extent><aixm:Surface srsName="urn:ogc:def:crs:EPSG::4326" gml:id="s"><gml:patches>{}{}</gml:patches></aixm:Surface></aixm:extent>"#,
        patch(hole),
        patch("")
    );
    let out = read(
        "t.xml",
        &message(&feature("WorkArea", "w", &[slice("WorkArea", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)])),
        &at("2026-01-15"),
    )
    .unwrap();
    let Some(Geometry::Polygon(parts)) = &layer(&out, "t WorkArea").features[0].geometry else { panic!("not drawn") };
    assert_eq!(parts.len(), 1);
    let notes = said(&out);
    assert!(notes.iter().any(|m| m.contains("1 ring or surface patch was left out")), "{notes:?}");
    assert!(notes.iter().any(|m| m.contains("1 border is given by reference")), "{notes:?}");
}

#[test]
fn a_chain_of_arcs_across_180_degrees_stays_whole() {
    let mut shapes = Shapes { budget: 1_000_000, pool: Pool::new(1 << 30), ..Shapes::default() };
    let mut notes = ShapeNotes::default();
    let c = [
        Coord::new(179.90, 10.0),
        Coord::new(179.95, 10.02),
        Coord::new(179.98, 10.0),
        Coord::new(-179.97, 9.98),
        Coord::new(-179.92, 10.0),
    ];
    let line = shapes.arcs_through(&c, "ArcString", &mut notes);
    assert!(line.windows(2).all(|w| (w[1].x - w[0].x).abs() < 1.0), "{line:?}");
}

// ---------------------------------------------------------------------------------------------
// From the second review of PR #2819.
// ---------------------------------------------------------------------------------------------

fn change(kind: &str, seq: u32, valid: &str, body: &str) -> String {
    slice("DesignatedPoint", kind, seq, 0, valid, body)
}

fn instant(date: &str) -> String {
    format!(r#"<gml:validTime><gml:TimeInstant gml:id="i"><gml:timePosition>{date}</gml:timePosition></gml:TimeInstant></gml:validTime>"#)
}

#[test]
fn a_snapshot_is_shown_as_it_is_and_changes_since_are_said() {
    let snap = snapshot_at("2026-01-01T00:00:00Z", "SNAP");
    let temp = |from: &str| change("TEMPDELTA", 1, &period(from, Some("2026-01-20T00:00:00Z")), "<aixm:name>TEMP</aixm:name>");
    let perm = change("PERMDELTA", 1, &instant("2026-01-10T00:00:00Z"), "<aixm:name>PERM</aixm:name>");
    for (slices, said) in [
        (vec![snap.clone()], false),
        // In force at its instant: it holds it already.
        (vec![snap.clone(), temp("2025-12-20T00:00:00Z")], false),
        (vec![snap.clone(), temp("2026-01-10T00:00:00Z")], true),
        (vec![snap.clone(), perm], true),
        // In force at its instant, ended since.
        (vec![snap.clone(), change("TEMPDELTA", 1, &period("2025-12-20T00:00:00Z", Some("2026-01-10T00:00:00Z")), "")], true),
        // An end that isn't a date may be between the two; a begin after both rules it out.
        (vec![snap.clone(), change("TEMPDELTA", 1, &period("2025-12-20T00:00:00Z", Some("bad")), "")], true),
        (vec![snap.clone(), change("TEMPDELTA", 1, "", "")], true),
        (vec![snap.clone(), change("TEMPDELTA", 1, &period("2027-01-01T00:00:00Z", Some("bad")), "")], false),
    ] {
        let (got, notes) = names(&message(&point("s", &slices)), "2026-01-15");
        assert_eq!(got, [Value::Text("SNAP".into())]);
        assert_eq!(notes.iter().any(|m| m.contains("1 feature shown as a SNAPSHOT that doesn't reflect changes")), said, "{notes:?}");
    }
    // One after the date, holding a permanent change not in force yet.
    let ahead = change("PERMDELTA", 1, &instant("2025-12-10T00:00:00Z"), "<aixm:name>SNAP</aixm:name>");
    let notes = names(&message(&point("s", &[snap.clone(), ahead])), "2025-12-01").1;
    assert!(notes.iter().any(|m| m.contains("SNAPSHOT that doesn't reflect")), "{notes:?}");
    // Withdrawn since: not shown.
    let end = r#"<aixm:featureLifetime><gml:TimePeriod gml:id="l"><gml:beginPosition>2020-01-01T00:00:00Z</gml:beginPosition><gml:endPosition>2026-01-10T00:00:00Z</gml:endPosition></gml:TimePeriod></aixm:featureLifetime>"#;
    let kept = point("k", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "KEPT")]);
    let bytes = message(&(point("s", &[snap, change("PERMDELTA", 1, &instant("2026-01-10T00:00:00Z"), end)]) + &kept));
    assert_eq!(names(&bytes, "2026-01-05").0.len(), 2);
    let (got, notes) = names(&bytes, "2026-01-15");
    assert_eq!(got, [Value::Text("KEPT".into())]);
    assert!(notes.iter().any(|m| m.contains("featureLifetime") && !m.contains("can't be read")), "{notes:?}");
}

#[test]
fn a_slice_whose_period_isnt_said_withholds_its_feature_while_it_may_apply() {
    let base = baseline(1, 0, "2025-01-01T00:00:00Z", None, "BASE");
    let kept = point("k", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "KEPT")]);
    let temp = |valid: &str| change("TEMPDELTA", 1, valid, "<aixm:name>TEMP</aixm:name>");
    let run = |t: String, date| names(&message(&(point("a", &[base.clone(), t]) + &kept)), date).0;
    assert_eq!(run(temp(""), "2026-01-15"), [Value::Text("KEPT".into())]);
    // An instant where a period is required: not before it, at least.
    let t = temp(&instant("2026-01-01T00:00:00Z"));
    assert_eq!(run(t.clone(), "2026-01-15"), [Value::Text("KEPT".into())]);
    assert_eq!(run(t, "2025-12-15").len(), 2);
    // A lifetime on a temporary change isn't used, read or not.
    let lifetime = r#"<aixm:name>TEMP</aixm:name><aixm:featureLifetime><gml:TimePeriod gml:id="l"><gml:beginPosition>bad</gml:beginPosition><gml:endPosition/></gml:TimePeriod></aixm:featureLifetime>"#;
    let t = change("TEMPDELTA", 1, &period("2026-01-01T00:00:00Z", None), lifetime);
    assert!(run(t, "2026-01-15").contains(&Value::Text("TEMP".into())));
}

#[test]
fn a_route_segment_is_never_drawn_as_a_point() {
    let written = r#"<aixm:end><aixm:EnRouteSegmentPoint gml:id="e"><aixm:pointChoice_position><aixm:Point gml:id="ge" srsName="urn:ogc:def:crs:EPSG::4326"><gml:pos>50 10</gml:pos></aixm:Point></aixm:pointChoice_position></aixm:EnRouteSegmentPoint></aixm:end>"#;
    let missing = r#"<aixm:start><aixm:EnRouteSegmentPoint gml:id="s"><aixm:pointChoice_fixDesignatedPoint xlink:href="urn:uuid:no"/></aixm:EnRouteSegmentPoint></aixm:start>"#;
    let nil = r#"<aixm:start xsi:nil="true" nilReason="unknown"/>"#;
    for (start, why) in [(missing, "names isn't in the file"), (nil, "start or end isn't given")] {
        let body = format!("{start}{written}");
        let seg = feature("RouteSegment", "rs", &[slice("RouteSegment", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)]);
        let out = read("t.xml", &message(&seg), &at("2026-01-15")).unwrap();
        assert_eq!(layer(&out, "t RouteSegment").features[0].geometry, None);
        assert!(said(&out).iter().any(|m| m.contains(why)), "{:?}", said(&out));
        assert!(said(&out).iter().any(|m| m.contains("1 shape")), "{:?}", said(&out));
    }
}

#[test]
fn a_shape_lost_beside_one_drawn_is_counted() {
    let light = |pos: &str| {
        format!(r#"<aixm:ElevatedPoint srsName="urn:ogc:def:crs:EPSG::4326" gml:id="p"><gml:pos>{pos}</gml:pos></aixm:ElevatedPoint>"#)
    };
    let run = |second: &str| {
        let body = format!(
            "<aixm:element><aixm:Group gml:id=\"g\"><aixm:a>{}</aixm:a><aixm:b>{}</aixm:b></aixm:Group></aixm:element>",
            light("52 -32"),
            light(second)
        );
        let f = feature("LightSystem", "l", &[slice("LightSystem", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)]);
        said(&read("t.xml", &message(&f), &at("2026-01-15")).unwrap())
    };
    assert!(run("abc def").iter().any(|m| m.contains("1 shape couldn't be read and is left out")));
    assert!(!run("52.1 -32").iter().any(|m| m.contains("left out")));
    assert!(!run("").iter().any(|m| m.contains("left out")));
}

#[test]
fn a_patch_lost_to_a_border_beside_one_drawn_is_counted() {
    let lost = r#"<gml:PolygonPatch><gml:exterior><gml:Ring><gml:curveMember xlink:href="urn:uuid:no"/></gml:Ring></gml:exterior></gml:PolygonPatch>"#;
    let square = r#"<gml:PolygonPatch><gml:exterior><gml:LinearRing><gml:posList>52 9 52 11 54 11 54 9 52 9</gml:posList></gml:LinearRing></gml:exterior></gml:PolygonPatch>"#;
    let body = format!(
        r#"<aixm:extent><aixm:Surface srsName="urn:ogc:def:crs:EPSG::4326" gml:id="s"><gml:patches>{lost}{square}</gml:patches></aixm:Surface></aixm:extent>"#
    );
    let f = feature("WorkArea", "w", &[slice("WorkArea", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)]);
    let notes = said(&read("t.xml", &message(&f), &at("2026-01-15")).unwrap());
    assert!(notes.iter().any(|m| m.contains("1 ring or surface patch was left out")), "{notes:?}");
}

#[test]
fn a_slice_that_cant_be_read_hides_nothing_it_cant_apply_to() {
    let base = baseline(1, 0, "2025-01-01T00:00:00Z", None, "BASE");
    // A change that begins after the date, its end not a date.
    let later = slice("DesignatedPoint", "TEMPDELTA", 2, 0, &period("2030-01-01T00:00:00Z", Some("bad")), "<aixm:name>X</aixm:name>");
    let bytes = message(&point("a", &[base.clone(), later]));
    assert_eq!(names(&bytes, "2026-01-15").0, [Value::Text("BASE".into())]);
    let e = read("t.xml", &bytes, &at("2031-01-15")).unwrap_err().to_string();
    assert!(e.contains("may apply"), "{e}");
    // A permanent change begun before the state on the date, its lifetime not a date.
    let instant = r#"<gml:validTime><gml:TimeInstant gml:id="i"><gml:timePosition>2024-01-01T00:00:00Z</gml:timePosition></gml:TimeInstant></gml:validTime>"#;
    let lifetime = r#"<aixm:featureLifetime><gml:TimePeriod gml:id="l"><gml:beginPosition>bad</gml:beginPosition><gml:endPosition/></gml:TimePeriod></aixm:featureLifetime>"#;
    let old = slice("DesignatedPoint", "PERMDELTA", 2, 0, instant, lifetime);
    assert_eq!(names(&message(&point("a", &[base, old])), "2026-01-15").0, [Value::Text("BASE".into())]);
}

#[test]
fn a_canceled_correction_of_one_that_cant_be_read_is_canceled() {
    let bad = slice("DesignatedPoint", "BASELINE", 1, 0, &period("bad", None), &named_point("A"));
    let canceled = slice("DesignatedPoint", "BASELINE", 1, 1, r#"<gml:validTime nilReason="inapplicable"/>"#, "");
    let kept = point("k", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "KEPT")]);
    let notes = names(&message(&(point("a", &[bad, canceled]) + &kept)), "2026-01-15").1;
    assert!(
        notes.iter().any(|m| m.contains("canceled")) && !notes.iter().any(|m| m.contains("feature left out: a time slice")),
        "{notes:?}"
    );
}

#[test]
fn a_change_or_snapshot_that_cant_be_read_withholds_its_feature() {
    let kept = point("k", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "KEPT")]);
    let temp = |corr, valid: &str| slice("DesignatedPoint", "TEMPDELTA", 2, corr, valid, "<aixm:name>TEMP</aixm:name>");
    let unknown = r#"<gml:validTime nilReason="unknown"/>"#;
    let base = baseline(1, 0, "2025-01-01T00:00:00Z", None, "BASE");
    for slices in [
        vec![base.clone(), temp(0, unknown)],
        vec![base.clone(), temp(0, &period("2026-01-01T00:00:00Z", None)), temp(1, unknown)],
        vec![snapshot_at("not-a-date", "SNAP")],
        vec![snapshot_at("2025-01-01T00:00:00Z", "OLD"), snapshot_at("not-a-date", "NEW")],
    ] {
        let (got, notes) = names(&message(&(point("a", &slices) + &kept)), "2026-01-15");
        assert_eq!(got, [Value::Text("KEPT".into())]);
        assert!(notes.iter().any(|m| m.contains("1 feature left out: a time slice of it that may apply")), "{notes:?}");
        assert!(!notes.iter().any(|m| m.contains("canceled")), "{notes:?}");
    }
    // One superseded by a correction that can be read withholds nothing.
    let (got, _) = names(&message(&point("a", &[base, temp(0, unknown), temp(1, &period("2026-01-01T00:00:00Z", None))])), "2026-01-15");
    assert_eq!(got, [Value::Text("TEMP".into())]);
}

#[test]
fn a_correction_that_cant_be_read_withholds_its_feature() {
    let unknown = slice("DesignatedPoint", "BASELINE", 1, 1, r#"<gml:validTime nilReason="unknown"/>"#, &named_point("CORRECTED"));
    let bytes = message(
        &(point("a", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "OLD"), unknown])
            + &point("b", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "KEPT")])),
    );
    let (got, notes) = names(&bytes, "2026-01-15");
    assert_eq!(got, [Value::Text("KEPT".into())]);
    assert!(notes.iter().any(|m| m.contains("1 feature left out: a time slice of it that may apply")), "{notes:?}");
    // A clean file says nothing of it.
    let notes = names(&message(&point("b", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "KEPT")])), "2026-01-15").1;
    assert!(!notes.iter().any(|m| m.contains("a time slice of it that may apply")), "{notes:?}");
}

fn structure(parts: &str) -> Vec<u8> {
    message(&feature(
        "VerticalStructure",
        "v",
        &[slice(
            "VerticalStructure",
            "BASELINE",
            1,
            0,
            &period("2025-01-01T00:00:00Z", None),
            &format!("<aixm:name>MAST</aixm:name>{parts}"),
        )],
    ))
}

fn part(id: &str, shapes: &str) -> String {
    format!(
        r#"<aixm:part><aixm:VerticalStructurePart gml:id="{id}"><aixm:designator>{id}</aixm:designator>{shapes}</aixm:VerticalStructurePart></aixm:part>"#
    )
}

const PART_POINT: &str = r#"<aixm:horizontalProjection_location><aixm:ElevatedPoint srsName="urn:ogc:def:crs:EPSG::4326" gml:id="p"><gml:pos>52 -32</gml:pos></aixm:ElevatedPoint></aixm:horizontalProjection_location>"#;

#[test]
fn a_structure_part_with_two_shapes_draws_the_first_and_says_so() {
    let line = r#"<aixm:horizontalProjection_linearExtent><aixm:ElevatedCurve srsName="urn:ogc:def:crs:EPSG::4326" gml:id="c"><gml:segments><gml:LineStringSegment><gml:posList>52 -32 52.1 -32</gml:posList></gml:LineStringSegment></gml:segments></aixm:ElevatedCurve></aixm:horizontalProjection_linearExtent>"#;
    let out = read("t.xml", &structure(&part("A", &format!("{PART_POINT}{line}"))), &at("2026-01-15")).unwrap();
    assert!(said(&out).iter().any(|m| m.contains("1 structure part holds more than one shape")), "{:?}", said(&out));
    let out = read("t.xml", &structure(&part("A", PART_POINT)), &at("2026-01-15")).unwrap();
    assert!(!said(&out).iter().any(|m| m.contains("more than one shape")), "{:?}", said(&out));
}

fn named_at(kind: &str, id: &str, lat: f64, lon: f64) -> String {
    let body = format!(
        r#"<aixm:name>{kind}</aixm:name><aixm:location><aixm:Point srsName="urn:ogc:def:crs:EPSG::4326" gml:id="g{kind}"><gml:pos>{lat} {lon}</gml:pos></aixm:Point></aixm:location>"#
    );
    feature(kind, id, &[slice(kind, "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)])
}

fn route_to(choice: &str, start_id: &str) -> String {
    let end = |name: &str, href: &str| {
        format!(
            r#"<aixm:{name}><aixm:EnRouteSegmentPoint gml:id="{name}"><aixm:{choice} xlink:href="urn:uuid:{href}"/></aixm:EnRouteSegmentPoint></aixm:{name}>"#
        )
    };
    let body = format!("{}{}", end("start", start_id), end("end", "far"));
    feature("RouteSegment", "rs", &[slice("RouteSegment", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)])
}

#[test]
fn a_route_end_is_the_point_of_the_kind_it_names() {
    let members = named_at("DesignatedPoint", "same", 50.0, 10.0)
        + &named_at("Navaid", "same", 55.0, 20.0)
        + &named_at("DesignatedPoint", "far", 50.0, 12.0);
    let out = read("t.xml", &message(&(members + &route_to("pointChoice_fixDesignatedPoint", "same"))), &at("2026-01-15")).unwrap();
    let Some(Geometry::Line(l)) = &layer(&out, "t RouteSegment").features[0].geometry else { panic!("not drawn") };
    assert_eq!(l[0].first(), Some(&Coord::new(10.0, 50.0)));
}

#[test]
fn a_route_segment_whose_ends_arent_in_the_file_is_kept_and_said() {
    let out = read("t.xml", &message(&route_to("pointChoice_fixDesignatedPoint", "missing")), &at("2026-01-15")).unwrap();
    let rs = layer(&out, "t RouteSegment");
    assert_eq!(rs.features.len(), 1);
    assert_eq!(rs.features[0].geometry, None);
    assert!(said(&out).iter().any(|m| m.contains("1 route segment is kept without a line")), "{:?}", said(&out));
    // The kind named and not in the file: not drawn to a point of another kind.
    let members = named_at("DesignatedPoint", "same", 50.0, 10.0) + &named_at("DesignatedPoint", "far", 50.0, 12.0);
    let out = read("t.xml", &message(&(members.clone() + &route_to("pointChoice_navaidSystem", "same"))), &at("2026-01-15")).unwrap();
    assert_eq!(layer(&out, "t RouteSegment").features[0].geometry, None);
    // Both ends found: nothing said of it.
    let out = read("t.xml", &message(&(members + &route_to("pointChoice_fixDesignatedPoint", "same"))), &at("2026-01-15")).unwrap();
    assert!(!said(&out).iter().any(|m| m.contains("kept without a line")), "{:?}", said(&out));
}

#[test]
fn a_structure_part_is_drawn_from_its_first_shape_that_can_be() {
    let bad_point = r#"<aixm:horizontalProjection_location><aixm:ElevatedPoint srsName="urn:ogc:def:crs:EPSG::4326" gml:id="p"><gml:pos>abc def</gml:pos></aixm:ElevatedPoint></aixm:horizontalProjection_location>"#;
    let line = r#"<aixm:horizontalProjection_linearExtent><aixm:ElevatedCurve srsName="urn:ogc:def:crs:EPSG::4326" gml:id="c"><gml:segments><gml:LineStringSegment><gml:posList>52 -32 52.1 -32</gml:posList></gml:LineStringSegment></gml:segments></aixm:ElevatedCurve></aixm:horizontalProjection_linearExtent>"#;
    let out = read("t.xml", &structure(&part("A", &format!("{bad_point}{line}"))), &at("2026-01-15")).unwrap();
    let vs = &out.iter().find(|(d, _)| d.name.starts_with("t VerticalStructure")).unwrap().0;
    assert!(matches!(vs.features[0].geometry, Some(Geometry::Line(_))));
    assert!(said(&out).iter().any(|m| m.contains("1 shape couldn't be read and is left out")), "{:?}", said(&out));
}

#[test]
fn a_patch_left_out_says_nothing_of_how_it_was_drawn() {
    let circle_with_hole = r#"<gml:PolygonPatch><gml:exterior><gml:Ring><gml:curveMember><gml:Curve gml:id="k1"><gml:segments><gml:CircleByCenterPoint numArc="1"><gml:pos>50 10</gml:pos><gml:radius uom="km">10</gml:radius></gml:CircleByCenterPoint></gml:segments></gml:Curve></gml:curveMember></gml:Ring></gml:exterior><gml:interior><gml:Ring><gml:curveMember xlink:href="urn:uuid:missing"/></gml:Ring></gml:interior></gml:PolygonPatch>"#;
    let square = r#"<gml:PolygonPatch><gml:exterior><gml:LinearRing><gml:posList>52 9 52 11 54 11 54 9 52 9</gml:posList></gml:LinearRing></gml:exterior></gml:PolygonPatch>"#;
    let body = format!(
        r#"<aixm:name>TWO</aixm:name><aixm:extent><aixm:Surface srsName="urn:ogc:def:crs:EPSG::4326" gml:id="s"><gml:patches>{circle_with_hole}{square}</gml:patches></aixm:Surface></aixm:extent>"#
    );
    let out = read(
        "t.xml",
        &message(&feature("WorkArea", "w", &[slice("WorkArea", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)])),
        &at("2026-01-15"),
    )
    .unwrap();
    assert!(layer(&out, "t WorkArea").features[0].geometry.is_some());
    let notes = said(&out);
    assert!(notes.iter().any(|m| m.contains("1 ring or surface patch was left out")), "{notes:?}");
    assert!(!notes.iter().any(|m| m.contains("arcs or circles")), "{notes:?}");
}

#[test]
fn a_long_edge_ending_near_180_degrees_is_near_a_point_across_it() {
    let line = [Coord::new(0.0, 0.0), Coord::new(179.999755859375, 0.0)];
    let (.., d) = nearest_on(&line, Coord::new(-180.0, 0.0)).unwrap();
    assert!(d < 50.0, "{d}");
    let (.., d) = nearest_on(&[Coord::new(179.0, 0.0), Coord::new(-179.0, 0.0)], Coord::new(0.0, 0.0)).unwrap();
    assert!(d > 19_000_000.0, "{d}");
}

#[test]
fn slices_that_cant_be_read_are_judged_by_the_dates_they_have() {
    let kept = point("k", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "KEPT")]);
    let run = |slices: &[String]| names(&message(&(point("a", slices) + &kept)), "2026-01-15");
    let shown = |slices: &[String], name: &str| run(slices).0.contains(&Value::Text(name.into()));
    let base = baseline(2, 0, "2025-01-01T00:00:00Z", None, "BASE");
    // A permanent change with no instant: not applied, and its feature withheld.
    let unplaced = r#"<gml:validTime><gml:TimeInstant gml:id="i"><gml:timePosition indeterminatePosition="unknown"/></gml:TimeInstant></gml:validTime>"#;
    assert_eq!(run(&[base.clone(), change("PERMDELTA", 1, unplaced, "<aixm:name>OTHER</aixm:name>")]).0, [Value::Text("KEPT".into())]);
    // A baseline that began before the one that holds, its end unread; and one that began after.
    assert!(shown(&[baseline(1, 0, "2020-01-01T00:00:00Z", Some("bad"), "OLD"), base.clone()], "BASE"));
    assert_eq!(run(&[baseline(1, 0, "2025-06-01T00:00:00Z", Some("bad"), "NEW"), base.clone()]).0, [Value::Text("KEPT".into())]);
    // A snapshot that isn't the nearest, its lifetime unread; and one that is.
    let lifetime = r#"<aixm:featureLifetime><gml:TimePeriod gml:id="l"><gml:beginPosition>bad</gml:beginPosition><gml:endPosition/></gml:TimePeriod></aixm:featureLifetime>"#;
    let unread = |date: &str| snapshot_at(date, "UNREAD").replace("<aixm:interpretation>", &format!("{lifetime}<aixm:interpretation>"));
    let snap = snapshot_at("2026-01-01T00:00:00Z", "SNAP");
    assert!(shown(&[unread("2024-01-01T00:00:00Z"), snap.clone()], "SNAP"));
    assert!(shown(&[unread("2027-01-01T00:00:00Z"), snap.clone()], "SNAP"));
    assert_eq!(run(&[unread("2026-01-10T00:00:00Z"), snap.clone()]).0, [Value::Text("KEPT".into())]);
    // A snapshot with no instant can't be placed, so it isn't chosen over one that can.
    for date in ["", "\" indeterminatePosition=\"unknown"] {
        let dated = snapshot_at("2026-06-01T00:00:00Z", "LATER");
        let undated = snapshot_at("X", "UNDATED").replace(
            "<gml:timePosition>X</gml:timePosition>",
            if date.is_empty() { "<gml:timePosition/>" } else { r#"<gml:timePosition indeterminatePosition="unknown"/>"# },
        );
        assert_eq!(run(&[undated, dated]).0, [Value::Text("KEPT".into())]);
    }
    // A canceled change is canceled, whatever its lifetime says.
    let canceled = change("PERMDELTA", 1, r#"<gml:validTime nilReason="inapplicable"/>"#, lifetime);
    assert!(shown(&[base.clone(), canceled], "BASE"));
    // A number that isn't one is said on a slice that can't be read too.
    let odd = baseline(7, 0, "bad", None, "X").replace("<aixm:sequenceNumber>7<", "<aixm:sequenceNumber>abc<");
    let notes = run(&[base, odd]).1;
    assert!(notes.iter().any(|m| m.contains("number that isn't a number read as 0")), "{notes:?}");
}

#[test]
fn a_drawn_route_segment_says_the_other_shapes_of_its_records() {
    let area = r#"<aixm:evaluationArea><aixm:Area gml:id="a"><aixm:surface><aixm:Surface srsName="urn:ogc:def:crs:EPSG::4326" gml:id="s"><gml:patches><gml:PolygonPatch><gml:exterior><gml:LinearRing><gml:posList>52 9 52 11 54 11 52 9</gml:posList></gml:LinearRing></gml:exterior></gml:PolygonPatch></gml:patches></aixm:Surface></aixm:surface></aixm:Area></aixm:evaluationArea>"#;
    let members = named_at("DesignatedPoint", "near", 50.0, 10.0) + &named_at("DesignatedPoint", "far", 50.0, 12.0);
    let plain = route_to("pointChoice_fixDesignatedPoint", "near");
    for (route, count) in [
        (plain.clone(), 0),
        (plain.replace("<aixm:start>", &format!("{area}<aixm:start>")), 1),
        (plain.replace("<aixm:end>", &format!("<aixm:end>{area}")), 1),
    ] {
        let out = read("t.xml", &message(&(members.clone() + &route)), &at("2026-01-15")).unwrap();
        assert!(layer(&out, "t RouteSegment").features[0].geometry.is_some());
        assert_eq!(said(&out).iter().filter(|m| m.contains("1 shape")).count(), count, "{:?}", said(&out));
    }
}

#[test]
fn a_second_position_in_a_route_end_is_counted() {
    let point = |id: &str, pos: &str| {
        format!(
            r#"<aixm:pointChoice_position><aixm:Point gml:id="{id}" srsName="urn:ogc:def:crs:EPSG::4326"><gml:pos>{pos}</gml:pos></aixm:Point></aixm:pointChoice_position>"#
        )
    };
    let end = |name: &str, inner: &str| {
        format!(r#"<aixm:{name}><aixm:EnRouteSegmentPoint gml:id="{name}">{inner}</aixm:EnRouteSegmentPoint></aixm:{name}>"#)
    };
    for (second, count) in [("", 0), (point("g3", "40 10").as_str(), 1)] {
        let body = end("start", &format!("{}{second}", point("g1", "50 10"))) + &end("end", &point("g2", "50 12"));
        let seg = feature("RouteSegment", "rs", &[slice("RouteSegment", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)]);
        let out = read("t.xml", &message(&seg), &at("2026-01-15")).unwrap();
        assert!(layer(&out, "t RouteSegment").features[0].geometry.is_some());
        assert_eq!(said(&out).iter().filter(|m| m.contains("1 shape")).count(), count, "{:?}", said(&out));
    }
}

#[test]
fn a_route_segments_shapes_are_told_apart_across_time_slices() {
    // The same node of two documents: the change's start, in the line, and the state's area, not.
    let written = |name: &str, pos: &str| {
        format!(
            r#"<aixm:{name}><aixm:EnRouteSegmentPoint gml:id="{name}"><aixm:pointChoice_position><aixm:Point gml:id="g{name}" srsName="urn:ogc:def:crs:EPSG::4326"><gml:pos>{pos}</gml:pos></aixm:Point></aixm:pointChoice_position></aixm:EnRouteSegmentPoint></aixm:{name}>"#
        )
    };
    let body = written("area", "40 10") + &written("end", "50 12");
    let base = slice("RouteSegment", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body);
    let temp = slice("RouteSegment", "TEMPDELTA", 1, 0, &period("2026-01-01T00:00:00Z", None), &written("start", "50 10"));
    let out = read("t.xml", &message(&feature("RouteSegment", "rs", &[base, temp])), &at("2026-01-15")).unwrap();
    assert!(layer(&out, "t RouteSegment").features[0].geometry.is_some());
    assert!(said(&out).iter().any(|m| m.contains("1 shape")), "{:?}", said(&out));
}

#[test]
fn a_snapshot_after_the_date_is_judged_by_its_own_lifetime() {
    let kept = point("k", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "KEPT")]);
    let snap = snapshot_at("2026-01-01T00:00:00Z", "SNAP");
    let life = |from: &str| {
        let life = format!(
            r#"<aixm:featureLifetime><gml:TimePeriod gml:id="l"><gml:beginPosition>{from}</gml:beginPosition><gml:endPosition indeterminatePosition="unknown"/></gml:TimePeriod></aixm:featureLifetime>"#
        );
        snap.replace("<aixm:interpretation>", &format!("{life}<aixm:interpretation>"))
    };
    let run = |s: String| names(&message(&(point("s", &[s]) + &kept)), "2025-12-01");
    assert_eq!(run(life("2025-12-10T00:00:00Z")).0, [Value::Text("KEPT".into())]);
    // Two at one instant: the later in the file, on either date.
    let two = message(&point("s", &[snap.clone(), snapshot_at("2026-01-01T00:00:00Z", "SECOND")]));
    for date in ["2025-12-01", "2026-01-15"] {
        assert_eq!(names(&two, date).0, [Value::Text("SECOND".into())]);
    }
    // A creation given by a change before it, read or not, isn't worked back: said.
    for from in ["2025-12-10T00:00:00Z", "bad"] {
        let created = format!(
            r#"<aixm:featureLifetime><gml:TimePeriod gml:id="l"><gml:beginPosition>{from}</gml:beginPosition><gml:endPosition indeterminatePosition="unknown"/></gml:TimePeriod></aixm:featureLifetime>"#
        );
        let perm = change("PERMDELTA", 1, &instant("2025-12-10T00:00:00Z"), &created);
        let (got, notes) = names(&message(&(point("s", &[snap.clone(), perm]) + &kept)), "2025-12-01");
        assert_eq!(got.len(), 2);
        assert!(notes.iter().any(|m| m.contains("may not have existed on it")), "{notes:?}");
        assert!(notes.iter().any(|m| m.contains("SNAPSHOT that doesn't reflect changes")), "{notes:?}");
    }
    for s in [life("2020-01-01T00:00:00Z"), snap.clone()] {
        let (got, notes) = run(s);
        assert_eq!(got.len(), 2);
        assert!(notes.iter().any(|m| m.contains("may not be its state on the date asked")), "{notes:?}");
    }
}

#[test]
fn an_empty_route_end_isnt_a_shape_that_isnt_drawn() {
    let empty = r#"<aixm:end><aixm:EnRouteSegmentPoint gml:id="e"><aixm:pointChoice_position><aixm:Point gml:id="ge" srsName="urn:ogc:def:crs:EPSG::4326"><gml:pos></gml:pos></aixm:Point></aixm:pointChoice_position></aixm:EnRouteSegmentPoint></aixm:end>"#;
    let seg = feature("RouteSegment", "rs", &[slice("RouteSegment", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), empty)]);
    let notes = said(&read("t.xml", &message(&seg), &at("2026-01-15")).unwrap());
    assert!(!notes.iter().any(|m| m.contains("1 shape")), "{notes:?}");
}

#[test]
fn an_empty_instant_is_said_once() {
    let perm =
        change("PERMDELTA", 1, r#"<gml:validTime><gml:TimeInstant gml:id="i"><gml:timePosition/></gml:TimeInstant></gml:validTime>"#, "");
    let kept = point("k", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "KEPT")]);
    let notes = names(&message(&(point("a", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "A"), perm]) + &kept)), "2026-01-15").1;
    assert!(notes.iter().any(|m| m.contains("1 feature left out: a time slice")), "{notes:?}");
    assert!(!notes.iter().any(|m| m.contains("read as open")), "{notes:?}");
}

#[test]
fn a_change_given_a_period_is_withheld_and_a_snapshot_is_read_at_its_start_and_said() {
    let kept = point("k", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "KEPT")]);
    let base = baseline(1, 0, "2025-01-01T00:00:00Z", None, "BASE");
    let valid = period("2026-01-01T00:00:00Z", Some("2026-02-01T00:00:00Z"));
    let run = |s: &[String], d| names(&message(&(point("a", s) + &kept)), d);
    let perm = change("PERMDELTA", 1, &valid, "<aixm:name>PERM</aixm:name>");
    assert_eq!(run(&[base.clone(), perm.clone()], "2025-12-15").0, [Value::Text("BASE".into()), Value::Text("KEPT".into())]);
    for d in ["2026-01-15", "2026-06-15"] {
        let (got, notes) = run(&[base.clone(), perm.clone()], d);
        assert_eq!(got, [Value::Text("KEPT".into())]);
        assert!(notes.iter().any(|m| m.contains("1 feature left out: a time slice")), "{notes:?}");
    }
    // One whose period spans the state's start may be made after it; one that ended by then isn't.
    let spans = |end| change("PERMDELTA", 1, &period("2024-12-01T00:00:00Z", end), "<aixm:name>PERM</aixm:name>");
    for (end, count) in [(Some("2025-06-01T00:00:00Z"), 1), (None, 1), (Some("bad"), 1), (Some("2025-01-01T00:00:00Z"), 2)] {
        assert_eq!(run(&[base.clone(), spans(end)], "2026-01-15").0.len(), count, "{end:?}");
    }
    // On the state's own date there is no time for it since; nor one that ended before the state,
    // its start not known.
    assert_eq!(run(&[base.clone(), spans(None)], "2025-01-01").0.len(), 2);
    let ended = |end: &str| {
        let valid = format!(
            r#"<gml:validTime><gml:TimePeriod gml:id="t"><gml:beginPosition indeterminatePosition="unknown"/><gml:endPosition>{end}</gml:endPosition></gml:TimePeriod></gml:validTime>"#
        );
        change("PERMDELTA", 1, &valid, "<aixm:name>PERM</aixm:name>")
    };
    assert_eq!(run(&[base.clone(), ended("2020-01-01T00:00:00Z")], "2026-01-15").0.len(), 2);
    assert_eq!(run(&[base.clone(), ended("2025-06-01T00:00:00Z")], "2026-01-15").0.len(), 1);
    // One that ends before it begins, whichever date is wrong.
    let reversed = change("PERMDELTA", 1, &period("2026-01-01T00:00:00Z", Some("2024-02-01T00:00:00Z")), "<aixm:name>PERM</aixm:name>");
    assert_eq!(run(&[base.clone(), reversed], "2026-01-15").0.len(), 1);
    let reversed = change("PERMDELTA", 1, &period("2026-02-01T00:00:00Z", Some("2024-02-01T00:00:00Z")), "<aixm:name>PERM</aixm:name>");
    let notes = run(&[snapshot_at("2026-03-01T00:00:00Z", "SNAP"), reversed], "2026-01-15").1;
    assert!(notes.iter().any(|m| m.contains("doesn't reflect changes")), "{notes:?}");
    // One with no date at all: withheld since the state, shown and said before a later snapshot.
    let undated = change("PERMDELTA", 1, &instant("bad"), "<aixm:name>PERM</aixm:name>");
    assert_eq!(run(&[base.clone(), undated.clone()], "2026-01-15").0.len(), 1);
    assert_eq!(run(&[base.clone(), undated.clone()], "2025-01-01").0.len(), 2);
    let (got, notes) = run(&[snapshot_at("2026-03-01T00:00:00Z", "SNAP"), undated], "2026-01-15");
    assert!(got.len() == 2 && notes.iter().any(|m| m.contains("doesn't reflect changes")), "{got:?} {notes:?}");
    // Past a snapshot's instant, or open, and before one later than the date: shown, and said.
    for end in [Some("2026-04-01T00:00:00Z"), None, Some("bad")] {
        let p = change("PERMDELTA", 1, &period("2026-01-01T00:00:00Z", end), "<aixm:name>PERM</aixm:name>");
        let (got, notes) = run(&[snapshot_at("2026-03-01T00:00:00Z", "SNAP"), p.clone()], "2026-01-15");
        assert!(got.len() == 2 && notes.iter().any(|m| m.contains("doesn't reflect changes")), "{end:?} {got:?} {notes:?}");
        // On its own date it reflects them all.
        let notes = run(&[snapshot_at("2026-01-15T00:00:00Z", "SNAP"), p], "2026-01-15").1;
        assert!(!notes.iter().any(|m| m.contains("doesn't reflect changes")), "{end:?} {notes:?}");
    }
    // And before a later snapshot: said.
    let later = run(&[snapshot_at("2026-03-01T00:00:00Z", "SNAP"), perm], "2026-01-15").1;
    assert!(later.iter().any(|m| m.contains("doesn't reflect changes")), "{later:?}");
    let said = |notes: &[String]| notes.iter().any(|m| m.contains("1 SNAPSHOT given a period"));
    // Its end isn't used, read or not.
    for end in ["PERM", ""] {
        let valid = format!(
            r#"<gml:validTime><gml:TimePeriod gml:id="t"><gml:beginPosition>2026-01-01T00:00:00Z</gml:beginPosition><gml:endPosition>{end}</gml:endPosition></gml:TimePeriod></gml:validTime>"#
        );
        let (got, notes) = run(&[slice("DesignatedPoint", "SNAPSHOT", 1, 0, &valid, &named_point("SNAP"))], "2026-01-15");
        assert!(got.len() == 2 && said(&notes) && !notes.iter().any(|m| m.contains("read as open")), "{got:?} {notes:?}");
    }
    // Its instant is its start, as one given that instant.
    let from = |s: String| {
        let out = read("t.xml", &message(&point("a", &[s])), &at("2026-01-15")).unwrap();
        value(layer(&out, "t DesignatedPoint"), 0, "validFrom")
    };
    let given = from(snapshot_at("2026-01-01T00:00:00Z", "SNAP"));
    assert_ne!(given, Value::Null);
    assert_eq!(from(slice("DesignatedPoint", "SNAPSHOT", 1, 0, &valid, &named_point("SNAP"))), given);
    let (got, notes) = run(&[slice("DesignatedPoint", "SNAPSHOT", 1, 0, &valid, &named_point("SNAP"))], "2026-01-15");
    assert!(got.len() == 2 && said(&notes), "{got:?} {notes:?}");
    assert!(!said(&run(&[snapshot_at("2026-01-01T00:00:00Z", "SNAP")], "2026-01-15").1));
}

#[test]
fn a_later_snapshot_wins_a_tie_read_or_not() {
    let kept = point("k", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "KEPT")]);
    let lifetime = r#"<aixm:featureLifetime><gml:TimePeriod gml:id="l"><gml:beginPosition>bad</gml:beginPosition><gml:endPosition/></gml:TimePeriod></aixm:featureLifetime>"#;
    let snap = snapshot_at("2026-01-01T00:00:00Z", "SNAP");
    let unread = snap.replace("<aixm:interpretation>", &format!("{lifetime}<aixm:interpretation>"));
    for d in ["2025-12-15", "2026-01-15"] {
        let run = |s: &[String]| names(&message(&(point("a", s) + &kept)), d).0;
        assert_eq!(run(&[unread.clone(), snap.clone()]), [Value::Text("SNAP".into()), Value::Text("KEPT".into())]);
        assert_eq!(run(&[snap.clone(), unread.clone()]), [Value::Text("KEPT".into())]);
    }
}

#[test]
fn a_feature_is_found_by_the_gml_id_of_any_of_its_members() {
    let member = |gid: &str, seq: u32, from: &str, to: Option<&str>, pos: &str| {
        let b = format!(
            r#"<aixm:location><aixm:Point srsName="urn:ogc:def:crs:EPSG::4326" gml:id="g"><gml:pos>{pos}</gml:pos></aixm:Point></aixm:location>"#
        );
        feature("DesignatedPoint", "near", &[slice("DesignatedPoint", "BASELINE", seq, 0, &period(from, to), &b)])
            .replace(r#"gml:id="f""#, &format!(r#"gml:id="{gid}""#))
    };
    let members = member("p-old", 1, "2020-01-01T00:00:00Z", Some("2025-01-01T00:00:00Z"), "40 10")
        + &member("p-new", 2, "2025-01-01T00:00:00Z", None, "50 10")
        + &named_at("DesignatedPoint", "far", 50.0, 12.0);
    for id in ["p-old", "p-new"] {
        let route = route_to("pointChoice_fixDesignatedPoint", "X").replace("urn:uuid:X", &format!("#{id}"));
        let out = read("t.xml", &message(&(members.clone() + &route)), &at("2026-01-15")).unwrap();
        let Some(Geometry::Line(l)) = &layer(&out, "t RouteSegment").features[0].geometry else { panic!("{id} not drawn") };
        assert_eq!(l[0].first(), Some(&Coord::new(10.0, 50.0)));
    }
}

#[test]
fn rows_past_the_tables_memory_are_left_out_and_said() {
    let wide: String = (0..1500).map(|i| format!("<aixm:p{i}>1</aixm:p{i}>")).collect();
    let one = |i: usize, more: &str| {
        point(
            &format!("p{i}"),
            &[slice("DesignatedPoint", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &(named_point("N") + more))],
        )
    };
    let rows = 400;
    let sparse = message(&(0..rows).map(|i| one(i, if i == 0 { &wide } else { "" })).collect::<String>());
    let narrow = message(&(0..rows).map(|i| one(i, "")).collect::<String>());
    let run = |bytes: &[u8], planned: usize| {
        let out = read_within("t.xml", bytes, &at("2026-01-15"), planned).unwrap();
        (layer(&out, "t DesignatedPoint").features.len(), said(&out))
    };
    // Sparse and wide, at the least memory a file of its size is admitted with: what the pool
    // holds, the rest said.
    let (kept, notes) = run(&sparse, sparse.len() * HELD_PER_BYTE);
    assert!(kept > 0 && kept < rows, "{kept}");
    assert!(
        notes.iter().any(|m| m.ends_with(&format!("{} rows are left out: the memory set aside for the read ran out making the table", rows - kept))),
        "{notes:?}"
    );
    // The same with room, and tall and narrow at the least: all kept, nothing said.
    for (n, notes) in [run(&sparse, usize::MAX), run(&narrow, narrow.len() * HELD_PER_BYTE)] {
        assert_eq!(n, rows);
        assert!(!notes.iter().any(|m| m.contains("left out")), "{notes:?}");
    }
}

#[test]
fn a_border_is_followed_by_the_gml_id_of_any_of_its_members() {
    // The past line goes by 50.2, the one in force by 50.7.
    let border = |gid: &str, seq: u32, from: &str, to: Option<&str>, mid: f64| {
        let b = format!(
            r#"<aixm:border><aixm:Curve srsName="urn:ogc:def:crs:EPSG::4326" gml:id="c-{gid}"><gml:segments><gml:LineStringSegment><gml:posList>50 9 {mid} 10 51 10</gml:posList></gml:LineStringSegment></gml:segments></aixm:Curve></aixm:border>"#
        );
        feature("GeoBorder", "line", &[slice("GeoBorder", "BASELINE", seq, 0, &period(from, to), &b)])
            .replace(r#"gml:id="f""#, &format!(r#"gml:id="{gid}""#))
    };
    let members = border("b-old", 1, "2020-01-01T00:00:00Z", Some("2025-01-01T00:00:00Z"), 50.2)
        + &border("b-new", 2, "2025-01-01T00:00:00Z", None, 50.7);
    // Its line then is the one in force, whichever member is named; a past line's own name isn't it.
    for (date, id, drawn) in [
        ("2026-01-15", "b-old", true),
        ("2026-01-15", "b-new", true),
        ("2026-01-15", "c-b-new", true),
        ("2026-01-15", "c-b-old", false),
        ("2022-01-15", "b-new", true),
        ("2022-01-15", "c-b-old", true),
        ("2022-01-15", "c-b-new", false),
    ] {
        let area = format!(
            r##"<aixm:extent><aixm:Surface srsName="urn:ogc:def:crs:EPSG::4326" gml:id="s"><gml:patches><gml:PolygonPatch><gml:exterior><gml:Ring><gml:curveMember xlink:href="#{id}"/><gml:curveMember><gml:Curve gml:id="k"><gml:segments><gml:LineStringSegment><gml:posList>51 10 51 9 50 9</gml:posList></gml:LineStringSegment></gml:segments></gml:Curve></gml:curveMember></gml:Ring></gml:exterior></gml:PolygonPatch></gml:patches></aixm:Surface></aixm:extent>"##
        );
        let f = feature("WorkArea", "w", &[slice("WorkArea", "BASELINE", 1, 0, &period("2020-01-01T00:00:00Z", None), &area)]);
        let out = read("t.xml", &message(&(members.clone() + &f)), &at(date)).unwrap();
        let g = layer(&out, "t WorkArea").features[0].geometry.as_ref();
        assert_eq!(g.is_some(), drawn, "{id}");
        if !drawn {
            assert!(said(&out).iter().any(|m| m.contains("not in force then")), "{:?}", said(&out));
            continue;
        }
        let r = ring(g.unwrap_or_else(|| panic!("{id}: {:?}", said(&out))));
        let by = |lat: f64| r.iter().any(|c| (c.x - 10.0).abs() < 1e-9 && (c.y - lat).abs() < 1e-9);
        let now = date.starts_with("2026");
        assert!(by(50.7) == now && by(50.2) != now, "{date} {id}: {r:?}");
    }
}

#[test]
fn a_border_named_two_ways_in_a_row_is_one_border() {
    let b = r#"<aixm:border><aixm:Curve srsName="urn:ogc:def:crs:EPSG::4326" gml:id="c"><gml:segments><gml:LineStringSegment><gml:posList>50 8 50 9 50 9.5 50 10 50 11</gml:posList></gml:LineStringSegment></gml:segments></aixm:Curve></aixm:border>"#;
    let border = |gid: &str, seq: u32, from: &str, to: Option<&str>| {
        feature("GeoBorder", "line", &[slice("GeoBorder", "BASELINE", seq, 0, &period(from, to), b)])
            .replace(r#"gml:id="f""#, &format!(r#"gml:id="{gid}""#))
    };
    let members =
        border("b-old", 1, "2020-01-01T00:00:00Z", Some("2025-01-01T00:00:00Z")) + &border("b-new", 2, "2025-01-01T00:00:00Z", None);
    let drawn = |refs: &[&str]| {
        let refs: String = refs.iter().map(|r| format!(r#"<gml:curveMember xlink:href="{r}"/>"#)).collect();
        let area = format!(
            r#"<aixm:extent><aixm:Surface srsName="urn:ogc:def:crs:EPSG::4326" gml:id="s"><gml:patches><gml:PolygonPatch><gml:exterior><gml:Ring>{refs}<gml:curveMember><gml:Curve gml:id="k"><gml:segments><gml:LineStringSegment><gml:posList>50 10 51 10 51 9 50 9</gml:posList></gml:LineStringSegment></gml:segments></gml:Curve></gml:curveMember></gml:Ring></gml:exterior></gml:PolygonPatch></gml:patches></aixm:Surface></aixm:extent>"#
        );
        let f = feature("WorkArea", "w", &[slice("WorkArea", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &area)]);
        let out = read("t.xml", &message(&(members.clone() + &f)), &at("2026-01-15")).unwrap();
        ring(layer(&out, "t WorkArea").features[0].geometry.as_ref().unwrap()).to_vec()
    };
    let once = drawn(&["#b-new"]);
    assert!(once.iter().all(|c| (8.999..=10.001).contains(&c.x)), "{once:?}");
    for refs in [["#b-old", "#b-new"], ["#c", "#b-new"], ["urn:uuid:line", "#b-old"]] {
        assert_eq!(drawn(&refs), once, "{refs:?}");
    }
}

#[test]
fn borders_of_alike_identifiers_are_told_apart_by_their_gml_ids() {
    let border = |id: &str, gid: &str, curve: &str, lat: f64| {
        let b = format!(
            r#"<aixm:border><aixm:Curve srsName="urn:ogc:def:crs:EPSG::4326" gml:id="{curve}"><gml:segments><gml:LineStringSegment><gml:posList>{lat} 9 {lat} 10</gml:posList></gml:LineStringSegment></gml:segments></aixm:Curve></aixm:border>"#
        );
        feature("GeoBorder", id, &[slice("GeoBorder", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &b)])
            .replace(r#"gml:id="f""#, &format!(r#"gml:id="{gid}""#))
    };
    let members = border("urn:uuid:X", "b1", "c1", 50.0) + &border("X", "b2", "c2", 40.0);
    let drawn = |name: &str, members: &str| {
        let area = format!(
            r#"<aixm:extent><aixm:Surface srsName="urn:ogc:def:crs:EPSG::4326" gml:id="s"><gml:patches><gml:PolygonPatch><gml:exterior><gml:Ring><gml:curveMember xlink:href="{name}"/><gml:curveMember><gml:Curve gml:id="k"><gml:segments><gml:LineStringSegment><gml:posList>45 10 45 9</gml:posList></gml:LineStringSegment></gml:segments></gml:Curve></gml:curveMember></gml:Ring></gml:exterior></gml:PolygonPatch></gml:patches></aixm:Surface></aixm:extent>"#
        );
        let f = feature("WorkArea", "w", &[slice("WorkArea", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &area)]);
        let out = read("t.xml", &message(&(members.to_string() + &f)), &at("2026-01-15")).unwrap();
        let lats = layer(&out, "t WorkArea").features[0].geometry.as_ref().map(|g| {
            let mut l: Vec<i64> = ring(g).iter().map(|c| c.y.round() as i64).collect();
            l.sort_unstable();
            l.dedup();
            l
        });
        (lats, said(&out))
    };
    // Each by its own gml:ids, and by its identifier as it is written.
    for (name, lat) in
        [("#b1", 50), ("#c1", 50), ("urn:uuid:X", 50), ("#//aixm:GeoBorder[@gml:id='b1']", 50), ("#b2", 40), ("#c2", 40), ("X", 40)]
    {
        let (lats, _) = drawn(name, &members);
        let lats = lats.unwrap_or_else(|| panic!("{name} not drawn"));
        assert!(lats.contains(&lat) && !lats.contains(&(90 - lat)), "{name}: {lats:?}");
    }
    // A name two have is neither's, and that is said; an identifier that looks like a gml:id isn't one.
    let shared = members.replace("c2", "c1");
    let (lats, notes) = drawn("#c1", &shared);
    assert_eq!(lats, None);
    assert!(notes.iter().any(|m| m.contains("has a name others share")), "{notes:?}");
    // Nor when one of the two isn't in force.
    let later = shared.replacen("2025-01-01T00:00:00Z", "2030-01-01T00:00:00Z", 1);
    assert_eq!(drawn("#c1", &later).0, None);
    // A UUID is the same in either case; another identifier isn't.
    let uuid = "f81d4fae-7dec-11d0-a765-00a0c91e6bf6";
    let one = border(uuid, "u", "cu", 50.0) + &border("Abc", "a", "ca", 40.0);
    for name in [uuid.to_string(), format!("urn:uuid:{}", uuid.to_uppercase()), format!("URN:UUID:{}", uuid.to_uppercase())] {
        assert!(drawn(&name, &one).0.is_some_and(|l| l.contains(&50)), "{name}");
    }
    assert_eq!(drawn("ABC", &one).0, None);
    // One not in force is no other: not drawn along the one whose identifier is alike.
    let past = members.replacen("2025-01-01T00:00:00Z", "2030-01-01T00:00:00Z", 1);
    for name in ["urn:uuid:X", "#b1"] {
        let (lats, notes) = drawn(name, &past);
        assert_eq!(lats, None, "{name}");
        assert!(notes.iter().any(|m| m.contains("not in force then")), "{notes:?}");
    }
    // Nor one of another document.
    for name in ["other.xml#//aixm:GeoBorder[@gml:id='b1']", "other.xml#b1"] {
        assert_eq!(drawn(name, &members).0, None, "{name}");
    }
    assert!(drawn("X", &past).0.is_some_and(|l| l.contains(&40)));
    let odd = members.clone() + &border("#b1", "b3", "c3", 40.0);
    assert!(drawn("#b1", &odd).0.is_some_and(|l| l.contains(&50)));
}

#[test]
fn a_border_not_in_the_file_spends_nothing_of_those_that_are() {
    let doc = format!(
        r#"<r {NS}><gml:exterior><gml:Ring><gml:curveMember xlink:href="urn:uuid:v"/><gml:curveMember xlink:href="urn:uuid:no1"/><gml:curveMember xlink:href="urn:uuid:no2"/></gml:Ring></gml:exterior></r>"#
    );
    let doc = roxmltree::Document::parse(&doc).unwrap();
    let mut shapes = Shapes { budget: 1000, scan_left: 1000, pool: Pool::new(1 << 30), ..Shapes::default() };
    shapes.add_border("v", [], vec![Coord::new(9.0, 50.0), Coord::new(10.0, 50.0)]);
    let mut notes = ShapeNotes::default();
    assert!(shapes.ring(doc.root_element().first_element_child().unwrap(), &mut notes).is_none());
    assert_eq!((notes.referenced, notes.border_allowance, shapes.budget, shapes.scan_left), (1, 0, 1000, 1000));
    // Nor the curves written before it.
    let doc = format!(
        r#"<r {NS}><gml:exterior><gml:Ring><gml:curveMember><gml:Curve gml:id="k" srsName="urn:ogc:def:crs:EPSG::4326"><gml:segments><gml:CircleByCenterPoint numArc="1"><gml:pos>50 10</gml:pos><gml:radius uom="km">10</gml:radius></gml:CircleByCenterPoint></gml:segments></gml:Curve></gml:curveMember><gml:curveMember xlink:href="urn:uuid:no"/></gml:Ring></gml:exterior></r>"#
    );
    let doc = roxmltree::Document::parse(&doc).unwrap();
    assert!(shapes.ring(doc.root_element().first_element_child().unwrap(), &mut notes).is_none());
    assert_eq!((shapes.budget, shapes.scan_left), (1000, 1000));
}

#[test]
fn a_period_that_ends_before_it_begins_withholds_its_feature() {
    let kept = point("k", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "KEPT")]);
    let base = baseline(1, 0, "2025-01-01T00:00:00Z", None, "BASE");
    for (begin, end) in [("2026-01-10T00:00:00Z", "2025-01-20T00:00:00Z"), ("2027-01-01T00:00:00Z", "2025-06-01T00:00:00Z")] {
        let valid = period(begin, Some(end));
        for kind in ["TEMPDELTA", "PERMDELTA"] {
            let (got, notes) =
                names(&message(&(point("a", &[base.clone(), change(kind, 1, &valid, "<aixm:name>X</aixm:name>")]) + &kept)), "2026-01-15");
            assert_eq!(got, [Value::Text("KEPT".into())], "{kind} {begin}");
            assert!(notes.iter().any(|m| m.contains("1 feature left out: a time slice")), "{notes:?}");
        }
        let (got, notes) = names(&message(&(point("a", &[baseline(1, 0, begin, Some(end), "BASE")]) + &kept)), "2026-01-15");
        assert_eq!(got, [Value::Text("KEPT".into())], "{begin}");
        assert!(notes.iter().any(|m| m.contains("1 feature left out: a time slice")), "{notes:?}");
    }
    // Before a later snapshot: shown, and said.
    let perm = change("PERMDELTA", 1, &period("2026-04-01T00:00:00Z", Some("2026-02-01T00:00:00Z")), "<aixm:name>X</aixm:name>");
    let (got, notes) = names(&message(&(point("a", &[snapshot_at("2026-03-01T00:00:00Z", "SNAP"), perm]) + &kept)), "2026-01-15");
    assert!(got.len() == 2 && notes.iter().any(|m| m.contains("doesn't reflect changes")), "{notes:?}");
}

#[test]
fn a_route_end_named_as_two_points_are_is_neither() {
    let far = named_at("DesignatedPoint", "far", 50.0, 12.0);
    let run = |points: &str, route: &str| {
        let out = read("t.xml", &message(&(points.to_string() + &far + route)), &at("2026-01-15")).unwrap();
        (layer(&out, "t RouteSegment").features[0].geometry.is_some(), said(&out))
    };
    let by_id = route_to("pointChoice_fixDesignatedPoint", "X");
    let by_gid = by_id.replace("urn:uuid:X", "#p");
    let two = |lat: f64| {
        (named_at("DesignatedPoint", "X", 50.0, 10.0) + &named_at("DesignatedPoint", "urn:uuid:X", lat, 10.0))
            .replace(r#"gml:id="f""#, r#"gml:id="p""#)
    };
    let (drawn, notes) = run(&two(40.0), &by_gid);
    assert!(!drawn && notes.iter().any(|m| m.contains("has a name others share")), "{notes:?}");
    // One written exactly so is that one.
    let start = |points: &str, route: &str| {
        let out = read("t.xml", &message(&(points.to_string() + &far + route)), &at("2026-01-15")).unwrap();
        match &layer(&out, "t RouteSegment").features[0].geometry {
            Some(Geometry::Line(l)) => l[0].first().copied(),
            _ => None,
        }
    };
    assert_eq!(start(&two(40.0), &by_id), Some(Coord::new(10.0, 40.0)));
    assert_eq!(start(&two(40.0), &by_id.replace("urn:uuid:X", "X")), Some(Coord::new(10.0, 50.0)));
    // One written without its prefix is found with it.
    assert_eq!(start(&named_at("DesignatedPoint", "X", 50.0, 10.0), &by_id), Some(Coord::new(10.0, 50.0)));
    // A choice of no known kind naming an identifier two kinds share: neither.
    let kinds = named_at("DesignatedPoint", "X", 50.0, 10.0) + &named_at("Navaid", "X", 40.0, 10.0);
    let unknown = by_id.replace("pointChoice_fixDesignatedPoint xlink:href=\"urn:uuid:X", "pointChoice_other xlink:href=\"urn:uuid:X");
    assert_eq!(start(&kinds, &unknown), None);
    assert_eq!(start(&kinds, &by_id), Some(Coord::new(10.0, 50.0)));
    // A UUID is the same in either case.
    let uuid = "f81d4fae-7dec-11d0-a765-00a0c91e6bf6";
    let upper = by_id.replace("urn:uuid:X", &format!("urn:uuid:{}", uuid.to_uppercase()));
    assert_eq!(start(&named_at("DesignatedPoint", uuid, 50.0, 10.0), &upper), Some(Coord::new(10.0, 50.0)));
    // A border's curve of the same gml:id as a point is no point.
    let curve = feature(
        "GeoBorder",
        "line",
        &[slice(
            "GeoBorder",
            "BASELINE",
            1,
            0,
            &period("2025-01-01T00:00:00Z", None),
            r#"<aixm:border><aixm:Curve srsName="urn:ogc:def:crs:EPSG::4326" gml:id="p"><gml:segments><gml:LineStringSegment><gml:posList>50 9 50 10</gml:posList></gml:LineStringSegment></gml:segments></aixm:Curve></aixm:border>"#,
        )],
    );
    let p = named_at("DesignatedPoint", "X", 50.0, 10.0).replace(r#"gml:id="f""#, r#"gml:id="p""#);
    assert_eq!(start(&(curve + &p), &by_gid), Some(Coord::new(10.0, 50.0)));
    // One of another document is none of this one's; an XPath into this one is.
    let here = named_at("DesignatedPoint", "X", 50.0, 10.0).replace(r#"gml:id="f""#, r#"gml:id="p""#);
    let xpath = "#/m/aixm:DesignatedPoint[@gml:id='p']";
    assert_eq!(start(&here, &by_gid.replace("#p", xpath)), Some(Coord::new(10.0, 50.0)));
    assert_eq!(start(&here, &by_gid.replace("#p", &format!("other.xml{xpath}"))), None);
    // Two kinds that write one UUID differently: a choice of no known kind is neither's.
    let both = named_at("DesignatedPoint", &uuid.to_uppercase(), 50.0, 10.0) + &named_at("Navaid", uuid, 40.0, 10.0);
    for name in [uuid.to_string(), uuid.to_uppercase(), format!("urn:uuid:{uuid}")] {
        assert_eq!(start(&both, &unknown.replace("urn:uuid:X", &name)), None, "{name}");
        assert_eq!(start(&both, &by_id.replace("urn:uuid:X", &name)), Some(Coord::new(10.0, 50.0)), "{name}");
    }
    // Any feature with a position, by its gml:id.
    let vor = named_at("VOR", "V", 50.0, 10.0).replace(r#"gml:id="f""#, r#"gml:id="p""#);
    assert_eq!(start(&vor, &by_gid), Some(Coord::new(10.0, 50.0)));
    // One not in force is no other of an alike identifier.
    let past =
        two(40.0).replace("2025-01-01T00:00:00Z", "2030-01-01T00:00:00Z").replacen("2030-01-01T00:00:00Z", "2025-01-01T00:00:00Z", 1);
    assert_eq!(start(&past, &by_id), None);
    assert_eq!(start(&past, &by_id.replace("urn:uuid:X", "X")), Some(Coord::new(10.0, 50.0)));
    // An identifier that looks like a gml:id isn't one.
    let odd = named_at("DesignatedPoint", "A", 50.0, 10.0).replace(r#"gml:id="f""#, r#"gml:id="p""#)
        + &named_at("DesignatedPoint", "#p", 40.0, 10.0);
    assert_eq!(start(&odd, &by_gid), Some(Coord::new(10.0, 50.0)));
}

#[test]
fn a_ring_member_that_names_nothing_isnt_a_missing_border() {
    for member in ["<gml:curveMember/>", r#"<gml:curveMember xlink:href=" "/>"#] {
        let area = format!(
            r#"<aixm:extent><aixm:Surface srsName="urn:ogc:def:crs:EPSG::4326" gml:id="s"><gml:patches><gml:PolygonPatch><gml:exterior><gml:Ring>{member}</gml:Ring></gml:exterior></gml:PolygonPatch></gml:patches></aixm:Surface></aixm:extent>"#
        );
        let f = feature("WorkArea", "w", &[slice("WorkArea", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &area)]);
        let notes = said(&read("t.xml", &message(&f), &at("2026-01-15")).unwrap());
        assert!(!notes.iter().any(|m| m.contains("border is given by reference")), "{notes:?}");
        assert!(notes.iter().any(|m| m.contains("1 ring or surface patch was left out")), "{notes:?}");
        // And spends nothing.
        let doc = format!(
            r#"<r {NS}><gml:exterior><gml:Ring><gml:curveMember><gml:Curve gml:id="k" srsName="urn:ogc:def:crs:EPSG::4326"><gml:segments><gml:CircleByCenterPoint numArc="1"><gml:pos>50 10</gml:pos><gml:radius uom="km">10</gml:radius></gml:CircleByCenterPoint></gml:segments></gml:Curve></gml:curveMember>{member}</gml:Ring></gml:exterior></r>"#
        );
        let doc = roxmltree::Document::parse(&doc).unwrap();
        let mut shapes = Shapes { budget: 1000, pool: Pool::new(1 << 30), ..Shapes::default() };
        assert!(shapes.ring(doc.root_element().first_element_child().unwrap(), &mut ShapeNotes::default()).is_none());
        assert_eq!(shapes.budget, 1000);
    }
}

#[test]
fn a_lifetime_that_ends_before_it_begins_withholds_its_feature_and_says_so() {
    let life = r#"<aixm:featureLifetime><gml:TimePeriod gml:id="l"><gml:beginPosition>2020-06-01T00:00:00Z</gml:beginPosition><gml:endPosition>2020-03-01T00:00:00Z</gml:endPosition></gml:TimePeriod></aixm:featureLifetime>"#;
    let kept = point("k", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "KEPT")]);
    let body = named_point("A") + life;
    let a = point("a", &[slice("DesignatedPoint", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)]);
    let (got, notes) = names(&message(&(a + &kept)), "2026-01-15");
    assert_eq!(got, [Value::Text("KEPT".into())]);
    assert!(notes.iter().any(|m| m.contains("1 feature left out: a time slice") && m.contains("ends before it begins")), "{notes:?}");
}

#[test]
fn a_feature_whose_members_write_its_uuid_differently_is_one() {
    let uuid = "f81d4fae-7dec-11d0-a765-00a0c91e6bf6";
    let base = point(uuid, &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "OLD")]);
    for other in [uuid.to_uppercase(), format!("urn:uuid:{uuid}"), format!("URN:UUID:{}", uuid.to_uppercase())] {
        let perm = point(&other, &[change("PERMDELTA", 1, &instant("2025-06-01T00:00:00Z"), "<aixm:name>NEW</aixm:name>")]);
        assert_eq!(names(&message(&(base.clone() + &perm)), "2026-01-15").0, [Value::Text("NEW".into())], "{other}");
        // And a route finds it.
        let far = named_at("DesignatedPoint", "far", 50.0, 12.0);
        let route = route_to("pointChoice_fixDesignatedPoint", uuid);
        let out = read("t.xml", &message(&(base.clone() + &perm + &far + &route)), &at("2026-01-15")).unwrap();
        assert!(layer(&out, "t RouteSegment").features[0].geometry.is_some(), "{other}");
    }
    // Identifiers that aren't UUIDs are as they are written.
    let two = point("abc", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "A")])
        + &point("ABC", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "B")]);
    assert_eq!(names(&message(&two), "2026-01-15").0.len(), 2);
}

#[test]
fn a_unit_is_numbered_as_its_value_is() {
    let rec = |limits: &str| {
        let body = format!("{}<aixm:annotation><aixm:Note gml:id=\"n\">{limits}</aixm:Note></aixm:annotation>", named_point("P"));
        let out = read(
            "t.xml",
            &message(&point("p", &[slice("DesignatedPoint", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)])),
            &at("2026-01-15"),
        )
        .unwrap();
        let ds = layer(&out, "t DesignatedPoint");
        ds.fields.iter().map(|f| f.name.clone()).filter(|n| n.contains("limit")).collect::<Vec<_>>()
    };
    let two = rec(r#"<aixm:limit uom="FT">100</aixm:limit><aixm:limit>200</aixm:limit>"#);
    assert!(two.contains(&"annotation_limit_1_uom".to_string()) && !two.iter().any(|n| n == "annotation_limit_uom"), "{two:?}");
    let one = rec(r#"<aixm:limit uom="FT">100</aixm:limit>"#);
    assert!(one.contains(&"annotation_limit_uom".to_string()), "{one:?}");
}

#[test]
fn a_hole_across_180_degrees_is_inside_its_exterior() {
    let body = r#"<aixm:extent><aixm:Surface srsName="urn:ogc:def:crs:EPSG::4326" gml:id="s"><gml:patches><gml:PolygonPatch><gml:exterior><gml:LinearRing><gml:posList>-10 178 -10 -178 10 -178 10 178 -10 178</gml:posList></gml:LinearRing></gml:exterior><gml:interior><gml:LinearRing><gml:posList>-5 -179 -5 179 5 179 5 -179 -5 -179</gml:posList></gml:LinearRing></gml:interior></gml:PolygonPatch></gml:patches></aixm:Surface></aixm:extent>"#;
    let out = read(
        "t.xml",
        &message(&feature("WorkArea", "w", &[slice("WorkArea", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), body)])),
        &at("2026-01-15"),
    )
    .unwrap();
    let Some(Geometry::Polygon(p)) = &layer(&out, "t WorkArea").features[0].geometry else { panic!() };
    let span = |r: &[Coord]| (r.iter().map(|c| c.x).fold(f64::MAX, f64::min), r.iter().map(|c| c.x).fold(f64::MIN, f64::max));
    let ((a, b), (c, d)) = (span(&p[0][0]), span(&p[0][1]));
    assert!(a <= c && d <= b, "{:?} {:?}", p[0][0], p[0][1]);
}

#[test]
fn a_message_past_the_memory_the_plugin_can_set_aside_is_refused_with_a_way_out() {
    let opts = at("2026-01-15");
    let e = read_within("donlon-aixm.xml", DONLON, &opts, DONLON.len()).unwrap_err().to_string();
    assert!(e.contains("takes about") && e.contains("read a smaller extract"), "{e}");
    assert!(read_within("donlon-aixm.xml", DONLON, &opts, DONLON.len() * HELD_PER_BYTE).is_ok());
}

#[test]
fn a_hole_is_kept_in_its_exteriors_span_however_wide() {
    let patch = |ext: &[(f64, f64)], hole: &[(f64, f64)]| {
        let pos = |r: &[(f64, f64)]| r.iter().map(|(x, y)| format!("{y} {x}")).collect::<Vec<_>>().join(" ");
        let body = format!(
            r#"<aixm:extent><aixm:Surface srsName="urn:ogc:def:crs:EPSG::4326" gml:id="s"><gml:patches><gml:PolygonPatch><gml:exterior><gml:LinearRing><gml:posList>{}</gml:posList></gml:LinearRing></gml:exterior><gml:interior><gml:LinearRing><gml:posList>{}</gml:posList></gml:LinearRing></gml:interior></gml:PolygonPatch></gml:patches></aixm:Surface></aixm:extent>"#,
            pos(ext),
            pos(hole)
        );
        let out = read(
            "t.xml",
            &message(&feature("WorkArea", "w", &[slice("WorkArea", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)])),
            &at("2026-01-15"),
        )
        .unwrap();
        let Some(Geometry::Polygon(p)) = layer(&out, "t WorkArea").features[0].geometry.clone() else { panic!() };
        let span = |r: &[Coord]| r.iter().fold((f64::MAX, f64::MIN), |(a, b), c| (a.min(c.x), b.max(c.x)));
        let ((a, b), (c, d)) = (span(&p[0][0]), span(&p[0][1]));
        assert!(a <= c && d <= b, "{:?} {:?}", p[0][0], p[0][1]);
    };
    // A wide exterior the hole's mean is far from, and one past 180 degrees.
    let wide = [(0.0, 0.0), (125.0, 0.0), (-110.0, 0.0), (-110.0, 10.0), (125.0, 10.0), (0.0, 10.0), (0.0, 5.0), (0.0, 0.0)];
    patch(&wide, &[(-120.0, 2.0), (-115.0, 2.0), (-115.0, 8.0), (-120.0, 8.0), (-120.0, 2.0)]);
    let around = [(-170.0, -5.0), (0.0, -5.0), (170.0, -5.0), (170.0, 5.0), (0.0, 5.0), (-170.0, 5.0), (-170.0, -5.0)];
    patch(&around, &[(159.0, -1.0), (161.0, -1.0), (161.0, 1.0), (159.0, 1.0), (159.0, -1.0)]);
}

#[test]
fn a_null_past_the_column_cap_costs_nothing() {
    let mut row = Row::default();
    for i in 0..MAX_COLUMNS {
        let _ = row.name(&format!("c{i}"), true);
    }
    let before = row.bytes;
    for _ in 0..3 {
        row.null("past");
    }
    assert_eq!(row.bytes, before);
}

#[test]
fn a_correction_left_out_at_the_limits_withholds_its_feature() {
    // Each slice declares its own namespace beside the feature's many: their scopes pass the
    // least memory a file of its size is admitted with, after the BASELINE's fits.
    let decls: String = (0..400).map(|i| format!(r#" xmlns:n{i}="urn:a-long-namespace-name-to-pay-for-{i}""#)).collect();
    let slice_in = |seq: u32, corr: u32, name: &str| {
        slice("DesignatedPoint", "BASELINE", seq, corr, &period("2025-01-01T00:00:00Z", None), &named_point(name)).replacen(
            "<aixm:DesignatedPointTimeSlice ",
            &format!(r#"<aixm:DesignatedPointTimeSlice xmlns:s{corr}="urn:s{corr}" "#),
            1,
        )
    };
    let slices: Vec<String> = (0..12).map(|c| slice_in(1, c, &format!("C{c}"))).collect();
    let p = point("a", &slices).replacen(r#"<aixm:DesignatedPoint "#, &format!("<aixm:DesignatedPoint{decls} "), 1);
    let kept = point("k", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "KEPT")]);
    let bytes = message(&(p + &kept));
    let planned = bytes.len() * HELD_PER_BYTE;
    let out = read_within("t.xml", &bytes, &at("2026-01-15"), planned).unwrap();
    let ds = layer(&out, "t DesignatedPoint");
    let names: Vec<Value> = (0..ds.features.len()).map(|i| value(ds, i, "name")).collect();
    assert_eq!(names, [Value::Text("KEPT".into())], "{:?}", said(&out));
    assert!(
        said(&out).iter().any(|m| m
            == "1 feature left out: the memory set aside for the read ran out holding a time slice of it, or the namespaces it is written in, to parse"),
        "{:?}",
        said(&out)
    );
    // With room, the latest correction holds.
    let out = read_within("t.xml", &bytes, &at("2026-01-15"), usize::MAX).unwrap();
    let ds = layer(&out, "t DesignatedPoint");
    assert!((0..ds.features.len()).any(|i| value(ds, i, "name") == Value::Text("C11".into())), "{:?}", said(&out));
}

#[test]
fn a_file_of_many_small_members_reads_whole_at_the_size_admitted() {
    // Each member and slice is parsed in a copy of the root's declarations: work done once each,
    // not memory kept, so a file of many small features (as the FAA's are) reads whole at the least
    // memory a file of its size is admitted with.
    let n = 2_000;
    let members: String =
        (0..n).map(|i| point(&format!("p{i}"), &[baseline(1, 0, "2025-01-01T00:00:00Z", None, &format!("P{i}"))])).collect();
    let bytes = message(&members);
    let planned = bytes.len() * HELD_PER_BYTE;
    let out = read_within("t.xml", &bytes, &at("2026-01-15"), planned).unwrap();
    assert_eq!(layer(&out, "t DesignatedPoint").features.len(), n);
    assert!(said(&out).is_empty(), "{:?}", said(&out));
}

fn unnumbered(s: String) -> String {
    let start = s.find("<aixm:sequenceNumber>").unwrap_or(0);
    let end = s.find("</aixm:correctionNumber>").map_or(start, |e| e + "</aixm:correctionNumber>".len());
    format!("{}{}", &s[..start], &s[end..])
}

#[test]
fn slices_with_no_sequence_number_are_each_their_own() {
    // Two BASELINEs one after the other, neither numbered: each holds in its own period.
    let bytes = message(&point(
        "a",
        &[
            unnumbered(baseline(1, 0, "2020-01-01T00:00:00Z", Some("2025-01-01T00:00:00Z"), "OLD")),
            unnumbered(baseline(1, 0, "2025-01-01T00:00:00Z", None, "NEW")),
        ],
    ));
    assert_eq!(names(&bytes, "2022-06-01").0, [Value::Text("OLD".into())]);
    assert_eq!(names(&bytes, "2026-01-15").0, [Value::Text("NEW".into())]);
    // Two TEMPDELTAs in force, neither numbered: each applies its own property.
    let temp = |body: &str| unnumbered(change("TEMPDELTA", 1, &period("2026-01-01T00:00:00Z", Some("2026-02-01T00:00:00Z")), body));
    let bytes = message(&point(
        "a",
        &[
            baseline(1, 0, "2025-01-01T00:00:00Z", None, "BASE"),
            temp("<aixm:designator>TEMP1</aixm:designator>"),
            temp("<aixm:type>OTHER</aixm:type>"),
        ],
    ));
    let out = read("t.xml", &bytes, &at("2026-01-15")).unwrap();
    let ds = layer(&out, "t DesignatedPoint");
    assert_eq!(value(ds, 0, "designator"), Value::Text("TEMP1".into()));
    assert_eq!(value(ds, 0, "type"), Value::Text("OTHER".into()));
    assert_eq!(value(ds, 0, "name"), Value::Text("BASE".into()));
    // Numbered alike, the higher correction still holds over the other.
    let bytes = message(&point(
        "a",
        &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "FIRST"), baseline(1, 1, "2025-01-01T00:00:00Z", None, "CORRECTED")],
    ));
    assert_eq!(names(&bytes, "2026-01-15").0, [Value::Text("CORRECTED".into())]);
}

#[test]
fn a_permdelta_after_a_closed_baseline_changes_it_from_its_instant() {
    let closed = baseline(1, 0, "2020-01-01T00:00:00Z", Some("2025-01-01T00:00:00Z"), "OLD");
    let renamed = change("PERMDELTA", 2, &instant("2025-01-01T00:00:00Z"), "<aixm:name>RENAMED</aixm:name>");
    let (got, notes) = names(&message(&point("a", &[closed.clone(), renamed])), "2026-01-15");
    assert_eq!(got, [Value::Text("RENAMED".into())]);
    assert!(!notes.iter().any(|m| m.contains("not in force")), "{notes:?}");
    // Its state goes on: no end of validity is shown.
    let out = read(
        "t.xml",
        &message(&point("a", &[closed.clone(), change("PERMDELTA", 2, &instant("2025-01-01T00:00:00Z"), "")])),
        &at("2026-01-15"),
    )
    .unwrap();
    assert_eq!(value(layer(&out, "t DesignatedPoint"), 0, "validTo"), Value::Null);
    // A PERMDELTA that ends the feature's lifetime withdraws it, and says so.
    let lifetime = r#"<aixm:featureLifetime><gml:TimePeriod gml:id="l"><gml:beginPosition>2020-01-01T00:00:00Z</gml:beginPosition><gml:endPosition>2025-01-01T00:00:00Z</gml:endPosition></gml:TimePeriod></aixm:featureLifetime>"#;
    let withdrawal = change("PERMDELTA", 2, &instant("2025-01-01T00:00:00Z"), lifetime);
    let kept = point("k", &[baseline(1, 0, "2020-01-01T00:00:00Z", None, "KEPT")]);
    let (got, notes) = names(&message(&(point("a", &[closed.clone(), withdrawal]) + &kept)), "2026-01-15");
    assert_eq!(got, [Value::Text("KEPT".into())]);
    assert!(notes.iter().any(|m| m.starts_with("1 feature withdrawn by")), "{notes:?}");
    assert!(!notes.iter().any(|m| m.contains("not in force")), "{notes:?}");
    // With no change after it, a closed BASELINE is still not in force.
    let (got, notes) = names(&message(&(point("a", &[closed]) + &kept)), "2026-01-15");
    assert_eq!(got, [Value::Text("KEPT".into())]);
    assert!(notes.iter().any(|m| m.starts_with("1 feature not in force")), "{notes:?}");
}

#[test]
fn a_closed_baseline_is_carried_only_by_a_permdelta_at_its_end() {
    let closed = baseline(1, 0, "2020-01-01T00:00:00Z", Some("2021-01-01T00:00:00Z"), "OLD");
    let kept = point("k", &[baseline(1, 0, "2020-01-01T00:00:00Z", None, "KEPT")]);
    // A PERMDELTA after a gap starts no state from the BASELINE that ended before it.
    let later = change("PERMDELTA", 2, &instant("2025-01-01T00:00:00Z"), "<aixm:name>RENAMED</aixm:name>");
    let (got, notes) = names(&message(&(point("a", &[closed.clone(), later]) + &kept)), "2026-01-15");
    assert_eq!(got, [Value::Text("KEPT".into())]);
    assert!(notes.iter().any(|m| m.starts_with("1 feature not in force")), "{notes:?}");
    // One at its end goes on from it.
    let at_end = change("PERMDELTA", 2, &instant("2021-01-01T00:00:00Z"), "<aixm:name>RENAMED</aixm:name>");
    let (got, notes) = names(&message(&(point("a", &[closed.clone(), at_end]) + &kept)), "2026-01-15");
    assert_eq!(got, [Value::Text("RENAMED".into()), Value::Text("KEPT".into())]);
    assert!(!notes.iter().any(|m| m.contains("not in force")), "{notes:?}");
    // One that can't be read and may be at its end leaves the feature out, said; one whose period
    // is all after the end doesn't carry it.
    let maybe = change("PERMDELTA", 2, &period("2020-06-01T00:00:00Z", Some("bad")), "<aixm:name>RENAMED</aixm:name>");
    let (got, notes) = names(&message(&(point("a", &[closed.clone(), maybe]) + &kept)), "2026-01-15");
    assert_eq!(got, [Value::Text("KEPT".into())]);
    assert!(notes.iter().any(|m| m.contains("1 feature left out: a time slice")), "{notes:?}");
    let after = change("PERMDELTA", 2, &period("2023-01-01T00:00:00Z", Some("bad")), "<aixm:name>RENAMED</aixm:name>");
    let (got, notes) = names(&message(&(point("a", &[closed, after]) + &kept)), "2026-01-15");
    assert_eq!(got, [Value::Text("KEPT".into())]);
    assert!(notes.iter().any(|m| m.starts_with("1 feature not in force")), "{notes:?}");
}

#[test]
fn unnumbered_slices_starting_together_hold_by_their_correction() {
    // A slice with a correction number and no sequence number.
    let no_sequence = |s: String| {
        s.replace("<aixm:sequenceNumber>1</aixm:sequenceNumber>", "").replace("<aixm:sequenceNumber>2</aixm:sequenceNumber>", "")
    };
    let with_correction = |corr: u32, name: &str| no_sequence(baseline(1, corr, "2025-01-01T00:00:00Z", None, name));
    // The higher correction holds, written first or last.
    for slices in
        [[with_correction(1, "CORRECTED"), with_correction(0, "FIRST")], [with_correction(0, "FIRST"), with_correction(1, "CORRECTED")]]
    {
        assert_eq!(names(&message(&point("a", &slices)), "2026-01-15").0, [Value::Text("CORRECTED".into())]);
    }
    // With the same correction, the later in the file.
    let slices = [with_correction(0, "FIRST"), with_correction(0, "SECOND")];
    assert_eq!(names(&message(&point("a", &slices)), "2026-01-15").0, [Value::Text("SECOND".into())]);
    // Unnumbered PERMDELTAs at one instant: the higher correction applies last.
    let perm = |corr: u32, name: &str| {
        no_sequence(slice(
            "DesignatedPoint",
            "PERMDELTA",
            2,
            corr,
            &instant("2025-06-01T00:00:00Z"),
            &format!("<aixm:name>{name}</aixm:name>"),
        ))
    };
    let base = baseline(1, 0, "2025-01-01T00:00:00Z", None, "BASE");
    let bytes = message(&point("a", &[base, perm(1, "CORRECTED"), perm(0, "FIRST")]));
    assert_eq!(names(&bytes, "2026-01-15").0, [Value::Text("CORRECTED".into())]);
}

fn work_area(srs: &str, pos_list: &str) -> Vec<u8> {
    let body = format!(
        r#"<aixm:extent><aixm:Surface srsName="{srs}" gml:id="s"><gml:patches><gml:PolygonPatch><gml:exterior><gml:LinearRing><gml:posList>{pos_list}</gml:posList></gml:LinearRing></gml:exterior></gml:PolygonPatch></gml:patches></aixm:Surface></aixm:extent>"#
    );
    message(&feature("WorkArea", "w", &[slice("WorkArea", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)]))
}

#[test]
fn a_pos_list_in_a_3d_system_is_read_in_threes() {
    let ring3 = "50 10 100 50 11 100 51 11 100 51 10 100 50 10 100";
    for srs in ["urn:ogc:def:crs:EPSG::4979", "urn:ogc:def:crs,crs:EPSG::4326,crs:EPSG::5714"] {
        let out = read("t.xml", &work_area(srs, ring3), &at("2026-01-15")).unwrap();
        let ds = layer(&out, "t WorkArea");
        let g = ds.features[0].geometry.as_ref().unwrap_or_else(|| panic!("{srs}: {:?}", said(&out)));
        assert_eq!(ring(g), [(10.0, 50.0), (11.0, 50.0), (11.0, 51.0), (10.0, 51.0), (10.0, 50.0)].map(|(x, y)| Coord::new(x, y)), "{srs}");
        assert!(said(&out).iter().any(|m| m.contains("Z")), "{srs}: {:?}", said(&out));
        assert!(!said(&out).iter().any(|m| m.contains("coordinate system") || m.contains("WGS 84")), "{srs}: {:?}", said(&out));
    }
    // In two dimensions, the same ring without heights says nothing.
    let out = read("t.xml", &work_area("urn:ogc:def:crs:EPSG::4326", "50 10 50 11 51 11 51 10 50 10"), &at("2026-01-15")).unwrap();
    assert_eq!(ring(layer(&out, "t WorkArea").features[0].geometry.as_ref().unwrap()).len(), 5);
    assert!(said(&out).is_empty(), "{:?}", said(&out));
}

#[test]
fn a_compound_system_is_read_by_its_horizontal_part() {
    let srs = "urn:ogc:def:crs,crs:EPSG::4326,crs:EPSG::5714";
    let bytes = String::from_utf8(message(&point("a", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "P")])))
        .unwrap()
        .replace("urn:ogc:def:crs:EPSG::4326", srs)
        .replace("<gml:pos>45.71 -35.17</gml:pos>", "<gml:pos>45.71 -35.17 12</gml:pos>");
    let out = read("t.xml", bytes.as_bytes(), &at("2026-01-15")).unwrap();
    assert_eq!(layer(&out, "t DesignatedPoint").features[0].geometry, Some(Geometry::Point(Coord::new(-35.17, 45.71))));
    assert!(!said(&out).iter().any(|m| m.contains("coordinate system") || m.contains("WGS 84")), "{:?}", said(&out));
}

#[test]
fn the_short_epsg_name_is_read_latitude_first_and_said() {
    let bytes = String::from_utf8(message(&point("a", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "P")])))
        .unwrap()
        .replace("urn:ogc:def:crs:EPSG::4326", "EPSG:4326");
    let out = read("t.xml", bytes.as_bytes(), &at("2026-01-15")).unwrap();
    assert_eq!(layer(&out, "t DesignatedPoint").features[0].geometry, Some(Geometry::Point(Coord::new(-35.17, 45.71))));
    assert!(
        said(&out).iter().any(|m| m.starts_with("1 geometry named by a system that states no axis order ('EPSG:4326'")),
        "{:?}",
        said(&out)
    );
    // The URN states its order: nothing is said.
    let (_, notes) = names(&message(&point("a", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "P")])), "2026-01-15");
    assert!(notes.is_empty(), "{notes:?}");
}

fn arc_with(radius: &str, start: &str, end: &str) -> Vec<u8> {
    String::from_utf8(arc_airspace(true))
        .unwrap()
        .replace(r#"<gml:radius uom="[nmi_i]">25.0</gml:radius>"#, radius)
        .replace(r#"<gml:startAngle uom="deg">-90.0</gml:startAngle>"#, &format!(r#"<gml:startAngle uom="deg">{start}</gml:startAngle>"#))
        .replace(r#"<gml:endAngle uom="deg">137.0</gml:endAngle>"#, &format!(r#"<gml:endAngle uom="deg">{end}</gml:endAngle>"#))
        .into_bytes()
}

/// A point of [`arc_with`]'s arc of 25 NM: on its circle, but not one of the geodesics' ends there.
fn on_arc_only(c: Coord, center: Coord) -> bool {
    let ends = [Coord::new(-36.89437338, 55.23116373), Coord::new(-35.67411607, 54.92816351)];
    (meters_between(c, center) - 25.0 * 1852.0).abs() < 1.0 && ends.iter().all(|e| meters_between(c, *e) > 1.0)
}

#[test]
fn a_radius_with_no_unit_leaves_its_ring_undrawn_and_says_so() {
    let out = read("t.xml", &arc_with("<gml:radius>25.0</gml:radius>", "-90.0", "137.0"), &at("2026-01-15")).unwrap();
    assert_eq!(layer(&out, "t Airspace").features[0].geometry, None);
    // One notice of the ring, not also one of a ring left out.
    let of_the_ring = |out: &[(Dataset, ReadReport)]| {
        said(out).into_iter().filter(|m| m.contains("radius gives no unit") || m.contains("surface patch")).collect::<Vec<_>>()
    };
    assert_eq!(of_the_ring(&out).len(), 1, "{:?}", said(&out));
    assert!(
        said(&out).iter().any(|m| m.contains("1 feature has an arc by its center whose radius gives no unit (uom)")),
        "{:?}",
        said(&out)
    );
    let out = read("t.xml", &arc_airspace(true), &at("2026-01-15")).unwrap();
    assert!(layer(&out, "t Airspace").features[0].geometry.is_some());
    assert!(!said(&out).iter().any(|m| m.contains("no unit")), "{:?}", said(&out));
}

#[test]
fn an_arc_with_the_same_start_and_end_is_one_point_and_said() {
    let radius = r#"<gml:radius uom="[nmi_i]">25.0</gml:radius>"#;
    let out = read("t.xml", &arc_with(radius, "45.0", "45.0"), &at("2026-01-15")).unwrap();
    let g = layer(&out, "t Airspace").features[0].geometry.clone();
    let center = Coord::new(-36.16666667, 55.23333333);
    let on: Vec<Coord> = ring(g.as_ref().unwrap()).iter().copied().filter(|c| on_arc_only(*c, center)).collect();
    assert_eq!(on.len(), 1, "{on:?}");
    assert!(said(&out).iter().any(|m| m.contains("start and end angles are the same")), "{:?}", said(&out));
    let out = read("t.xml", &arc_airspace(true), &at("2026-01-15")).unwrap();
    assert!(!said(&out).iter().any(|m| m.contains("start and end angles")), "{:?}", said(&out));
}

#[test]
fn an_arc_by_center_runs_clockwise_only_when_its_start_is_the_smaller() {
    // The AIXM guidance ("Arc by center example"; Digital NOTAM, "Item E"): in EPSG::4326 the
    // angles are bearings, and the arc is clockwise when startAngle is lower than endAngle,
    // otherwise counter-clockwise. 350 to 10 runs counter-clockwise, the long way round through
    // south; -10 to 10 the short way through north.
    let radius = r#"<gml:radius uom="[nmi_i]">25.0</gml:radius>"#;
    let center = Coord::new(-36.16666667, 55.23333333);
    let arc = |start: &str, end: &str| -> Vec<Coord> {
        let out = read("t.xml", &arc_with(radius, start, end), &at("2026-01-15")).unwrap();
        let g = layer(&out, "t Airspace").features[0].geometry.clone().unwrap();
        ring(&g).iter().copied().filter(|c| on_arc_only(*c, center)).collect()
    };
    let long = arc("350.0", "10.0");
    assert!(long.iter().any(|c| c.y < center.y - 0.4), "the long way passes south of the center");
    let short = arc("-10.0", "10.0");
    assert!(short.iter().all(|c| c.y > center.y + 0.4), "the short way stays north of the center");
    assert!(short.len() < long.len());
}

#[test]
fn a_three_point_arc_is_a_circle_on_the_ellipsoid() {
    // A 150 NM arc through three points on the geodesic circle about a center: drawn on that circle.
    let center = Coord::new(10.0, 50.0);
    let r = 150.0 * 1852.0;
    let on = |bearing: f64| crate::geo::wgs84_direct(center, bearing, r).0;
    let mut shapes = Shapes { budget: 1_000_000, pool: Pool::new(1 << 30), ..Shapes::default() };
    let mut notes = ShapeNotes::default();
    let arc = shapes.arc_through(on(300.0), on(30.0), on(120.0), false, &mut notes);
    assert!(notes.arcs && !notes.straight_arcs);
    assert!(arc.len() > 100);
    for c in &arc {
        assert!((meters_between(*c, center) - r).abs() < 0.01, "{c:?}: {}", meters_between(*c, center) - r);
    }
    for w in arc.windows(2) {
        let (len, azimuth, _) = crate::geo::wgs84_inverse(w[0], w[1]);
        let mid = crate::geo::wgs84_direct(w[0], azimuth, len / 2.0).0;
        assert!((meters_between(mid, center) - r).abs() < 1.0);
    }
    // Through the middle point, clockwise from 300 through north to 120.
    assert!(arc.iter().any(|c| meters_between(*c, on(30.0)) < 1.0));
    let bearing = |c: &Coord| crate::geo::wgs84_inverse(center, *c).1.rem_euclid(360.0);
    assert!(
        arc.iter().all(|c| {
            let b = bearing(c);
            b >= 299.99 || b <= 120.01
        }),
        "not the other way round"
    );
    // A circle through three, the same circle all round.
    let circle = shapes.arc_through(on(0.0), on(120.0), on(240.0), true, &mut notes);
    assert!(circle.iter().all(|c| (meters_between(*c, center) - r).abs() < 0.01));
}

#[test]
fn an_arc_through_three_points_close_together_is_drawn_without_a_notice() {
    // Three points 0.01° of bearing apart on circles of 10 m to 1,000 km: on the circle, however
    // the fit ends, and nothing said of a straight arc (the straight lines are within the tolerance).
    let center = Coord::new(10.0, 50.0);
    for r in [10.0, 10_000.0, 1_000_000.0] {
        let on = |bearing: f64| crate::geo::wgs84_direct(center, bearing, r).0;
        let mut shapes = Shapes { budget: 1_000_000, pool: Pool::new(1 << 30), ..Shapes::default() };
        let mut notes = ShapeNotes::default();
        let arc = shapes.arc_through(on(40.0), on(40.01), on(40.02), false, &mut notes);
        assert!(!notes.straight_arcs, "{r}");
        for c in &arc {
            assert!((meters_between(*c, center) - r).abs() < 0.01, "{r} {c:?}: {}", meters_between(*c, center) - r);
        }
    }
    // Three in a line with the middle one past the end, or a circle through three nearly in a
    // line: drawn straight, and said.
    let mut shapes = Shapes { budget: 1_000_000, pool: Pool::new(1 << 30), ..Shapes::default() };
    let mut notes = ShapeNotes::default();
    let (a, b, m) = (Coord::new(10.0, 50.0), Coord::new(10.0, 50.1), Coord::new(10.0, 50.2));
    shapes.arc_through(a, m, b, false, &mut notes);
    assert!(notes.straight_arcs);
    let mut notes = ShapeNotes::default();
    shapes.arc_through(a, Coord::new(10.0, 50.05), b, true, &mut notes);
    assert!(notes.straight_arcs);
    // The settled fit is still the same circle to a centimeter.
    let on = |bearing: f64| crate::geo::wgs84_direct(center, bearing, 5_000_000.0).0;
    let mut notes = ShapeNotes::default();
    let arc = shapes.arc_through(on(300.0), on(330.0), on(359.0), false, &mut notes);
    assert!(notes.arcs && !notes.straight_arcs);
    assert!(arc.iter().all(|c| (meters_between(*c, center) - 5_000_000.0).abs() < 0.01));
}

#[test]
fn a_longitude_past_180_is_written_within_it() {
    let at_lon = |lon: &str| {
        String::from_utf8(message(&point("a", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "P")])))
            .unwrap()
            .replace("<gml:pos>45.71 -35.17</gml:pos>", &format!("<gml:pos>45.71 {lon}</gml:pos>"))
    };
    let out = read("t.xml", at_lon("200").as_bytes(), &at("2026-01-15")).unwrap();
    assert_eq!(layer(&out, "t DesignatedPoint").features[0].geometry, Some(Geometry::Point(Coord::new(-160.0, 45.71))));
    let out = read("t.xml", at_lon("-500").as_bytes(), &at("2026-01-15")).unwrap();
    assert_eq!(layer(&out, "t DesignatedPoint").features[0].geometry, Some(Geometry::Point(Coord::new(-140.0, 45.71))));
    // A ring starting past 180 starts within it, and stays continuous.
    let out = read("t.xml", &work_area("urn:ogc:def:crs:EPSG::4326", "0 190 0 191 1 191 1 190 0 190"), &at("2026-01-15")).unwrap();
    let g = layer(&out, "t WorkArea").features[0].geometry.clone().unwrap();
    assert_eq!(ring(&g)[0], Coord::new(-170.0, 0.0));
    assert!(ring(&g).iter().all(|c| (-171.0..=-169.0).contains(&c.x)), "{:?}", ring(&g));
    // One within it is as written.
    let out = read("t.xml", at_lon("179.5").as_bytes(), &at("2026-01-15")).unwrap();
    assert_eq!(layer(&out, "t DesignatedPoint").features[0].geometry, Some(Geometry::Point(Coord::new(179.5, 45.71))));
}

#[test]
fn a_local_reference_names_its_features_identifier() {
    let uuid = "0a1b2c3d-0000-4000-8000-00000000abcd";
    let target = point(uuid, &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "TARGET")]).replacen(r#"gml:id="f""#, r#"gml:id="DP1""#, 1);
    let by = |href: &str| {
        let body = format!(r#"{}<aixm:reference xlink:href="{href}"/>"#, named_point("REF"));
        point("ref", &[slice("DesignatedPoint", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)]).replacen(
            r#"gml:id="f""#,
            r#"gml:id="DP2""#,
            1,
        )
    };
    let read_ref = |href: &str| {
        let out = read("t.xml", &message(&(target.clone() + &by(href))), &at("2026-01-15")).unwrap();
        let ds = layer(&out, "t DesignatedPoint");
        (value(ds, row_where(ds, "name", "REF"), "reference"), said(&out))
    };
    // By its gml:id, by an XPath to it, and by its UUID in upper case: its identifier, said nothing.
    for href in [
        "#DP1",
        "#/message:AIXMBasicMessage/message:hasMember/aixm:DesignatedPoint[@gml:id='DP1']",
        &format!("URN:UUID:{}", uuid.to_uppercase()),
    ] {
        let (v, notes) = read_ref(href);
        assert_eq!(v, Value::Text(uuid.into()), "{href}");
        assert!(notes.is_empty(), "{href}: {notes:?}");
    }
    // One that names no feature is kept as written, and counted.
    let (v, notes) = read_ref("#NOWHERE");
    assert_eq!(v, Value::Text("NOWHERE".into()));
    assert!(notes.iter().any(|m| m.contains("1 reference to a gml:id in the file (#…) names no feature there")), "{notes:?}");
    // The identifier column leaves off urn:uuid: in either case.
    let out = read(
        "t.xml",
        &message(&point(&format!("URN:UUID:{uuid}"), &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "U")])),
        &at("2026-01-15"),
    )
    .unwrap();
    assert_eq!(value(layer(&out, "t DesignatedPoint"), 0, "identifier"), Value::Text(uuid.into()));
}

#[test]
fn kinds_with_nothing_to_draw_are_tables() {
    let unit = feature(
        "Unit",
        "u1",
        &[slice(
            "Unit",
            "BASELINE",
            1,
            0,
            &period("2025-01-01T00:00:00Z", None),
            "<aixm:name>DONLON ACC</aixm:name><aixm:type>ACC</aixm:type>",
        )],
    );
    let channel = feature(
        "RadioCommunicationChannel",
        "c1",
        &[slice(
            "RadioCommunicationChannel",
            "BASELINE",
            1,
            0,
            &period("2025-01-01T00:00:00Z", None),
            r#"<aixm:frequencyTransmission uom="MHZ">121.5</aixm:frequencyTransmission>"#,
        )],
    );
    let p = point("a", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "A")]);
    let out = read("t.xml", &message(&(unit + &channel + &p)), &at("2026-01-15")).unwrap();
    let units = layer(&out, "t Unit");
    assert_eq!(units.geometry_type, GeometryType::None);
    assert_eq!(value(units, 0, "name"), Value::Text("DONLON ACC".into()));
    let channels = layer(&out, "t RadioCommunicationChannel");
    assert_eq!(value(channels, 0, "frequencyTransmission"), Value::Float(121.5));
    assert_eq!(value(channels, 0, "frequencyTransmission_uom"), Value::Text("MHZ".into()));
    assert!(said(&out).is_empty(), "{:?}", said(&out));
}

#[test]
fn nested_patches_read_each_position_once() {
    // Each patch holds the next inside its ring: read as patches at every depth, each ring's
    // positions with all those below it, the positions read grow as the square of the depth.
    let ring = "50 10 50 11 51 11 51 10 50 10";
    let mut patch = String::new();
    for _ in 0..50 {
        patch = format!(
            "<gml:PolygonPatch><gml:exterior><gml:LinearRing><gml:posList>{ring}</gml:posList>{patch}</gml:LinearRing></gml:exterior></gml:PolygonPatch>"
        );
    }
    let body = format!(
        r#"<aixm:extent><aixm:Surface srsName="urn:ogc:def:crs:EPSG::4326" gml:id="s"><gml:patches>{patch}</gml:patches></aixm:Surface></aixm:extent>"#
    );
    let bytes = message(&feature("WorkArea", "w", &[slice("WorkArea", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)]));
    let out = read("t.xml", &bytes, &at("2026-01-15")).unwrap();
    match &layer(&out, "t WorkArea").features[0].geometry {
        Some(Geometry::Polygon(p)) => assert_eq!((p.len(), p[0].len(), p[0][0].len()), (1, 1, 5)),
        other => panic!("{other:?}"),
    }
}

/// A GeoBorder whose line is `list` (positions latitude first).
fn border(id: &str, list: &str) -> String {
    let body = format!(
        r#"<aixm:name>{id}</aixm:name><aixm:border><aixm:Curve gml:id="B{id}" srsName="urn:ogc:def:crs:EPSG::4326"><gml:segments><gml:LineStringSegment><gml:posList>{list}</gml:posList></gml:LineStringSegment></gml:segments></aixm:Curve></aixm:border>"#
    );
    feature("GeoBorder", id, &[slice("GeoBorder", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)])
}

#[test]
fn a_file_dense_with_coordinates_reads_whole_at_the_size_admitted() {
    // Positions of WRITTEN_POSITION_BYTES (four decimals), a GeoBorder's read twice (for the
    // borders that follow it, and for its own row) and paid for once, at the least memory a file of
    // its size is admitted with.
    let n = 20_000;
    let list: String = (0..n).map(|i| format!("50.{:04} 10.{:04} ", i % 10, i % 7)).collect();
    assert_eq!(list.len(), n as usize * WRITTEN_POSITION_BYTES);
    let bytes = message(&border("g", &list));
    let planned = bytes.len() * HELD_PER_BYTE;
    let out = read_within("t.xml", &bytes, &at("2026-01-15"), planned).unwrap();
    match &layer(&out, "t GeoBorder").features[0].geometry {
        Some(Geometry::Line(l)) => assert_eq!(l[0].len(), n as usize),
        other => panic!("{other:?}"),
    }
    assert!(said(&out).is_empty(), "{:?}", said(&out));
    // Just past it, it is refused before it is read, with a way out.
    let e = read_within("t.xml", &bytes, &at("2026-01-15"), planned - 1).unwrap_err().to_string();
    assert!(e.contains("read a smaller extract"), "{e}");
}

#[test]
fn a_file_of_compact_coordinates_at_the_web_limits_reads_whole() {
    // The web plugin's limits at a sixty-fourth of their size: the largest file admitted, of
    // airspaces whose positions are written with four decimals, reads every position, as a 40 MB
    // message does at the limits themselves.
    let limits = Limits { max_file_bytes: MAX_FILE_BYTES / 64, planned: PLANNED / 64, ..Limits::WEB };
    let largest = limits.planned / HELD_PER_BYTE;
    let n = 1_000;
    let list = |a: usize| -> String {
        let ring: Vec<String> =
            (0..n - 1).map(|i| format!("{:.4} {:.4}", 50.0 + (a * n + i) as f64 * 1e-4, 10.0 + (i % 50) as f64 * 1e-4)).collect();
        format!("{} {}", ring.join(" "), ring[0])
    };
    let surface = |a: usize| {
        let body = format!(
            r#"<aixm:name>A{a}</aixm:name><aixm:geometryComponent><aixm:AirspaceGeometryComponent gml:id="c"><aixm:operation>BASE</aixm:operation><aixm:operationSequence>1</aixm:operationSequence><aixm:theAirspaceVolume><aixm:AirspaceVolume gml:id="v"><aixm:horizontalProjection><aixm:Surface srsName="urn:ogc:def:crs:EPSG::4326" gml:id="s"><gml:patches><gml:PolygonPatch><gml:exterior><gml:LinearRing><gml:posList>{}</gml:posList></gml:LinearRing></gml:exterior></gml:PolygonPatch></gml:patches></aixm:Surface></aixm:horizontalProjection></aixm:AirspaceVolume></aixm:theAirspaceVolume></aixm:AirspaceGeometryComponent></aixm:geometryComponent>"#,
            list(a)
        );
        feature("Airspace", &format!("a{a}"), &[slice("Airspace", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)])
    };
    let mut members = String::new();
    let mut count = 0;
    while message(&(members.clone() + &surface(count))).len() <= largest {
        members.push_str(&surface(count));
        count += 1;
    }
    let bytes = message(&members);
    assert!(bytes.len() > largest - 2 * surface(0).len() && bytes.len() <= largest, "{} of {largest}", bytes.len());
    let out = read_limited("t.xml", &bytes, &at("2026-01-15"), &limits).unwrap();
    let ds = layer(&out, "t Airspace");
    assert_eq!(ds.features.len(), count);
    assert!(ds.features.iter().all(|f| f.geometry.as_ref().is_some_and(|g| ring(g).len() == n)));
    assert!(said(&out).is_empty(), "{:?}", said(&out));
}

#[test]
fn coordinates_running_out_leave_the_features_after_out_and_say_how_many() {
    // Positions of a byte or two each pass what a file of this size is allowed: the features read
    // before are kept, the one they run out in is kept without the shape, the rest left out.
    let dense: String = "0 0 ".repeat(40_000);
    let members =
        border("first", "50 10 50 11") + &border("dense", &dense) + &border("third", "50 12 50 13") + &border("fourth", "50 14 50 15");
    let bytes = message(&members);
    let out = read_within("t.xml", &bytes, &at("2026-01-15"), bytes.len() * HELD_PER_BYTE).unwrap();
    let ds = layer(&out, "t GeoBorder");
    assert_eq!(ds.features.len(), 2);
    assert_eq!(value(ds, 0, "identifier"), Value::Text("first".into()));
    assert!(ds.features[0].geometry.is_some());
    assert_eq!(value(ds, 1, "identifier"), Value::Text("dense".into()));
    assert_eq!(ds.features[1].geometry, None);
    let notes = said(&out);
    assert!(
        notes.iter().any(|m| m
            == "the file writes more coordinates than the memory set aside for the read holds: they ran out in feature 'dense', which is kept without the shapes past that point, and the 2 features after it are left out: read a smaller extract"),
        "{notes:?}"
    );
    // With room for them, all are read and nothing is said of coordinates.
    let out = read_within("t.xml", &bytes, &at("2026-01-15"), usize::MAX).unwrap();
    assert_eq!(layer(&out, "t GeoBorder").features.len(), 4);
    assert!(!said(&out).iter().any(|m| m.contains("coordinates")), "{:?}", said(&out));
}

#[test]
fn file_text_in_messages_is_shown_safely_and_cut() {
    assert_eq!(clean("a\u{202e}b\u{2066}c\nd\u{200f}", 80), "a\u{fffd}b\u{fffd}c\u{fffd}d\u{fffd}");
    // Arabic letter mark, line and paragraph separators, zero-width characters and the byte order mark.
    for c in ['\u{061c}', '\u{2028}', '\u{2029}', '\u{200b}', '\u{200c}', '\u{200d}', '\u{feff}'] {
        assert_eq!(clean(&format!("a{c}b"), 80), "a\u{fffd}b", "{:x}", c as u32);
    }
    // Other text, letters of right-to-left scripts too, is kept as it is.
    assert_eq!(clean("ab \u{0627}\u{0644} \u{05d0} é", 80), "ab \u{0627}\u{0644} \u{05d0} é");
    let long = "x".repeat(100);
    assert_eq!(quoted(&long), format!("{}…", "x".repeat(80)));
    assert_eq!(quoted("short"), "short");
    // A system name that hides text and runs on is cut and shown plainly.
    let srs = format!("urn:ogc:def:crs:EPSG::32633\u{202e}{}", "y".repeat(500));
    let bytes = String::from_utf8(message(&point("a", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "P")])))
        .unwrap()
        .replace("urn:ogc:def:crs:EPSG::4326", &srs);
    let out = read("t.xml", bytes.as_bytes(), &at("2026-01-15")).unwrap();
    let m = said(&out).into_iter().find(|m| m.contains("doesn't read as longitude/latitude")).unwrap();
    assert!(!m.contains('\u{202e}') && m.contains('\u{fffd}') && m.contains("…") && m.len() < 300, "{m}");
    // An airspace operation written by the file, too.
    let op = format!("SUBTR\u{202e}{}", "Z".repeat(200));
    let out = read("t.xml", &one_volume(&format!(r#"<aixm:geometryComponent><aixm:AirspaceGeometryComponent gml:id="c"><aixm:operation>{op}</aixm:operation>VOLUME</aixm:AirspaceGeometryComponent></aixm:geometryComponent>"#)), &at("2026-01-15")).unwrap();
    let m = said(&out).into_iter().find(|m| m.contains("kept without a shape")).unwrap();
    assert!(!m.contains('\u{202e}') && m.contains("…") && m.len() < 400, "{m}");
}

#[test]
fn long_names_cut_alike_stay_apart_and_are_said() {
    let (a, b) = (format!("p{}a", "q".repeat(300)), format!("p{}b", "q".repeat(300)));
    let body = format!("{}<aixm:{a}>1</aixm:{a}><aixm:{b}>2</aixm:{b}>", named_point("P"));
    let bytes = message(&point("a", &[slice("DesignatedPoint", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)]));
    let out = read("t.xml", &bytes, &at("2026-01-15")).unwrap();
    let ds = layer(&out, "t DesignatedPoint");
    let cut = clean(&a, MAX_NAME);
    assert_eq!(value(ds, 0, &cut), Value::Int(1));
    assert_eq!(value(ds, 0, &format!("{cut}2")), Value::Int(2));
    assert!(
        said(&out).iter().any(|m| m == &format!("t DesignatedPoint: 2 columns' names, made from the file's names, are cut at {MAX_NAME} characters (\"…\"), with a number after them where they would be another's")),
        "{:?}",
        said(&out)
    );
    // The same long name on another row is the same column; names within the length aren't said.
    let short = format!("{}<aixm:short>3</aixm:short>", named_point("P"));
    let bytes = message(&point("a", &[slice("DesignatedPoint", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &short)]));
    let out = read("t.xml", &bytes, &at("2026-01-15")).unwrap();
    assert!(!said(&out).iter().any(|m| m.contains("cut at")), "{:?}", said(&out));
    let mut l = Layer::default();
    assert_eq!((l.column(&a, true), l.column(&b, true), l.column(&a, true)), (Some(0), Some(1), Some(0)));
    assert_eq!(l.shortened, 2);
}

#[test]
fn names_from_the_file_are_kept_to_a_length_and_paths_are_left_off() {
    let tag = format!("p{}", "q".repeat(300));
    let body = format!("{}<aixm:{tag}>1</aixm:{tag}>", named_point("P"));
    let bytes = message(&point("a", &[slice("DesignatedPoint", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)]));
    for name in ["C:\\data\\run\\t.xml", "/home/me/t.xml", "t.xml"] {
        let out = read(name, &bytes, &at("2026-01-15")).unwrap();
        let ds = layer(&out, "t DesignatedPoint");
        assert!(ds.fields.iter().all(|f| f.name.chars().count() <= MAX_NAME + 1), "{name}");
        assert!(ds.fields.iter().any(|f| f.name.ends_with('…')));
    }
    let e = read("/secret/dir/x.kml", b"<kml xmlns=\"http://www.opengis.net/kml/2.2\"/>", &at("2026-01-15")).unwrap_err().to_string();
    assert!(e.starts_with("x.kml: not an AIXM message"), "{e}");
}

#[test]
fn a_file_past_the_limits_given_is_refused_before_it_is_read_and_says_them() {
    let opts = at("2026-01-15");
    let small =
        Limits { max_file_bytes: DONLON.len() - 1, planned: usize::MAX, max_file_is: "this reader takes", max_added_points: usize::MAX };
    let e = read_limited("/data/donlon-aixm.xml", DONLON, &opts, &small).unwrap_err().to_string();
    assert_eq!(e, "donlon-aixm.xml is larger than the 0 MB this reader takes: read a smaller extract of it");
    // At the limit it is read, as with the WebAssembly plugin's.
    let exact = Limits { max_file_bytes: DONLON.len(), ..small };
    assert_eq!(
        read_limited("donlon-aixm.xml", DONLON, &opts, &exact).unwrap().len(),
        read("donlon-aixm.xml", DONLON, &opts).unwrap().len()
    );
    // A planned allowance too small for the read refuses it too, before reading.
    let tight = Limits { planned: DONLON.len(), ..exact };
    assert!(read_limited("donlon-aixm.xml", DONLON, &opts, &tight).unwrap_err().to_string().contains("more than the plugin can set aside"));
    assert_eq!(Limits::WEB.max_file_bytes, 64 << 20);
}

#[test]
fn the_points_arcs_and_geodesics_may_add_follow_the_limits() {
    // One for each byte of the file, at least 1,000,000, within what the reply holds when the
    // limits say it; the pool bounds them as they are added.
    let all = Limits::WEB.max_added_points;
    assert_eq!(added_points(0, all), 1_000_000);
    assert_eq!(added_points(10 << 20, all), 10 << 20);
    let reply = crate::output::added_points_within(240 << 20);
    assert_eq!(reply, 2_419_790, "the figure the README and AIXM (Desktop) give");
    assert_eq!(added_points(300 << 20, reply), reply);
    assert_eq!(added_points(6 << 20, reply), reply);
}

#[test]
fn arcs_are_said_to_be_drawn_with_fewer_points_only_when_points_were_refused() {
    // No points may be added: a file with no arcs needs none, and says nothing of them.
    let none = Limits { max_added_points: 0, ..Limits::WEB };
    let refused = "arcs and geodesics added more points than the file's size, the memory set aside for the read or the result's size allows: the rest were drawn with fewer points";
    let plain = message(&point("a", &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "P")]));
    let out = read_limited("t.xml", &plain, &at("2026-01-15"), &none).unwrap();
    assert!(!said(&out).iter().any(|m| m == refused), "{:?}", said(&out));
    // An arc needing them is drawn with fewer, and that is said.
    let out = read_limited("t.xml", &arc_airspace(true), &at("2026-01-15"), &none).unwrap();
    assert!(said(&out).iter().any(|m| m == refused), "{:?}", said(&out));
    // With room for them, nothing is.
    let out = read_limited("t.xml", &arc_airspace(true), &at("2026-01-15"), &Limits::WEB).unwrap();
    assert!(!said(&out).iter().any(|m| m == refused), "{:?}", said(&out));
}

#[test]
fn the_pool_never_holds_more_than_it_was_made_with() {
    // Taking past what is left takes nothing; giving back never makes it more than it was.
    let pool = Pool::new(100);
    let shared = pool.clone();
    assert!(pool.take(60) && !shared.take(41) && shared.left() == 40);
    assert!(shared.take(40) && pool.left() == 0 && !pool.take(1));
    pool.give(70);
    shared.give(70);
    assert_eq!(pool.left(), 100);
    // At the web plugin's limits, at a native program's (the desktop's 1,584 MiB for files of up
    // to 512 MB), and at a plan of three times the file: the read holds no more than the plan, and
    // every file admitted has room for a position for each WRITTEN_POSITION_BYTES of it beside the
    // rest of what it keeps.
    let desktop = Limits {
        max_file_bytes: 512 << 20,
        planned: 1584 << 20,
        max_file_is: "",
        max_added_points: crate::output::added_points_within(240 << 20),
    };
    assert!(Limits::WEB.plan_holds() && desktop.plan_holds());
    for len in [0, 1, 1000, 1 << 20, 10 << 20, 64 << 20, 512 << 20] {
        assert!(Limits { max_file_bytes: len, planned: len * HELD_PER_BYTE, ..desktop }.plan_holds(), "{len}");
    }
}

/// The web plugin's limits at a sixty-fourth of their size: a 2 MiB plan.
fn web_at_a_sixty_fourth() -> Limits {
    Limits { max_file_bytes: MAX_FILE_BYTES / 64, planned: PLANNED / 64, ..Limits::WEB }
}

#[test]
fn a_file_of_many_distinct_nested_paths_reads_whole() {
    // Every feature's extension holds a property of its own long name: each path is new, and they
    // come to more than a sixty-fourth of the plan (2 MiB of path text at the web plugin's limits,
    // here 32 KiB of a 2 MiB plan), which a fixed share for paths held. In the shared pool, they fit.
    let n = 100;
    let long = "a".repeat(72);
    let members: String = (0..n)
        .map(|i| {
            let body = format!(
                r#"{}<aixm:extension><x:PointExtension xmlns:x="urn:x" gml:id="e{i}"><x:property{long}{i:03}><x:value{long}{i:03}>V{i}</x:value{long}{i:03}></x:property{long}{i:03}></x:PointExtension></aixm:extension>"#,
                named_point(&format!("P{i}"))
            );
            point(&format!("p{i}"), &[slice("DesignatedPoint", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)])
        })
        .collect();
    let bytes = message(&members);
    let limits = web_at_a_sixty_fourth();
    assert!(bytes.len() * HELD_PER_BYTE <= limits.planned, "{}", bytes.len());
    // What the paths hold, as the read charges them: more than a sixty-fourth of the plan.
    let path_bytes: usize = (0..n)
        .map(|i| {
            let steps = [format!("property{long}{i:03}"), format!("value{long}{i:03}")];
            2 * steps.iter().map(|s| s.len() + VALUE_OVERHEAD).sum::<usize>() + 4 * VALUE_OVERHEAD
        })
        .sum();
    assert!(path_bytes > limits.planned / 64, "{path_bytes}");
    let out = read_limited("t.xml", &bytes, &at("2026-01-15"), &limits).unwrap();
    let ds = layer(&out, "t DesignatedPoint");
    assert_eq!(ds.features.len(), n);
    for i in [0, n / 2, n - 1] {
        let field = ds.fields.iter().find(|f| f.name.contains(&format!("value{long}{i:03}"))).map(|f| f.name.clone()).unwrap();
        let row = (0..n).find(|&r| value(ds, r, "name") == Value::Text(format!("P{i}"))).unwrap();
        assert_eq!(value(ds, row, &field), Value::Text(format!("V{i}")));
    }
    assert!(said(&out).is_empty(), "{:?}", said(&out));
}

#[test]
fn members_each_declaring_their_own_namespaces_read_whole() {
    // Each member's feature declares namespaces of its own: each slice's scope is kept for the
    // whole read, and together they come to more than a sixty-fourth of the plan, which a fixed
    // share for them and the slices wrapped in them held. In the shared pool, every feature reads.
    let n = 300;
    let members: String = (0..n)
        .map(|i| {
            let decls: String = (0..8).map(|k| format!(r#" xmlns:n{k}="urn:example:member-{i}-namespace-{k}""#)).collect();
            point(&format!("p{i}"), &[baseline(1, 0, "2025-01-01T00:00:00Z", None, &format!("P{i}"))]).replacen(
                "<aixm:DesignatedPoint ",
                &format!("<aixm:DesignatedPoint{decls} "),
                1,
            )
        })
        .collect();
    let bytes = message(&members);
    let limits = web_at_a_sixty_fourth();
    assert!(bytes.len() * HELD_PER_BYTE <= limits.planned, "{}", bytes.len());
    // Each scope is the root's declarations and the member's, kept twice.
    assert!(n * 2 * (NS.len() + 8 * 40) > limits.planned / 64);
    let out = read_limited("t.xml", &bytes, &at("2026-01-15"), &limits).unwrap();
    assert_eq!(layer(&out, "t DesignatedPoint").features.len(), n);
    assert!(said(&out).is_empty(), "{:?}", said(&out));
}

#[test]
fn a_root_declaring_more_than_its_small_members_hold_reads_whole() {
    // The root declares namespaces of long names, several times what each small member holds, and
    // each member and slice is parsed in a copy of them: more copying than four times the file (and
    // the 16 MiB a file was allowed whatever its size), counted from the members and slices, so the
    // file reads whole.
    let decls: String = (0..40)
        .map(|k| format!(r#" xmlns:r{k}="urn:example:a-root-namespace-with-a-long-name-of-its-own-{k:03}-{}""#, "x".repeat(40)))
        .collect();
    let n = 4_000;
    let members: String =
        (0..n).map(|i| point(&format!("p{i}"), &[baseline(1, 0, "2025-01-01T00:00:00Z", None, &format!("P{i}"))])).collect();
    let bytes = message(&members);
    let bytes = String::from_utf8(bytes).unwrap().replacen(NS, &format!("{NS}{decls}"), 1).into_bytes();
    let member = members.len() / n;
    assert!(decls.len() > 3 * member, "{} {member}", decls.len());
    let copies = n * (NS.len() + decls.len() + 7);
    assert!(copies > (16 << 20).max(4 * bytes.len()), "{copies}");
    let out = read("t.xml", &bytes, &at("2026-01-15")).unwrap();
    assert_eq!(layer(&out, "t DesignatedPoint").features.len(), n);
    assert!(said(&out).is_empty(), "{:?}", said(&out));
    // A root whose declarations, copied for every member, would pass what the file's size allows is
    // refused before it is read, with a way out.
    let huge = format!(r#" xmlns:big="urn:{}""#, "y".repeat(400_000));
    let few: String = (0..200).map(|i| point(&format!("p{i}"), &[baseline(1, 0, "2025-01-01T00:00:00Z", None, "P")])).collect();
    let hostile = String::from_utf8(message(&few)).unwrap().replacen(NS, &format!("{NS}{huge}"), 1).into_bytes();
    let e = read("t.xml", &hostile, &at("2026-01-15")).unwrap_err().to_string();
    assert!(
        e.contains("copies the namespace declarations in force for each of its 200 members")
            && e.contains("declares fewer or shorter namespaces"),
        "{e}"
    );
}

#[test]
fn copies_of_a_row_are_held_in_the_pool_at_what_they_hold_while_built() {
    // A structure of many values and many parts: each part's row is a copy of the structure's,
    // held until all are read. A row being built holds far more than its values' text (each column's
    // name in a list, a set and a map), and the copies are held at that, so no more are kept than
    // the pool holds; counted at their text, the plan would hold several times as many.
    let values: String = (0..200).map(|i| format!("<aixm:p{i}>x</aixm:p{i}>")).collect();
    let parts = "<aixm:part><aixm:VerticalStructurePart gml:id=\"q\"/></aixm:part>".repeat(1000);
    let body = format!("<aixm:name>MANY</aixm:name>{values}{parts}");
    let bytes = message(&feature(
        "VerticalStructure",
        "v",
        &[slice("VerticalStructure", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)],
    ));
    let limits = web_at_a_sixty_fourth();
    let out = read_limited("t.xml", &bytes, &at("2026-01-15"), &limits).unwrap();
    let rows: usize = out.iter().map(|(d, _)| d.features.len()).sum();
    assert!(rows > 0 && rows * 200 * ROW_COLUMN_OVERHEAD <= limits.planned, "{rows} rows");
    assert!(rows * 200 * (4 + VALUE_OVERHEAD) * 3 < limits.planned, "counted at their text, more would fit: {rows}");
    assert!(
        said(&out).iter().any(|m| m.ends_with("rows left out: the memory set aside for the read ran out holding rows")),
        "{:?}",
        said(&out)
    );
}

#[test]
fn running_out_of_the_pool_keeps_what_was_read_and_says_which_kind_ran_out() {
    // A long value on every one of many records, each a row: at the least memory a file of its size
    // is admitted with, the rows run out the pool. Those read first are kept, and the rest counted
    // as rows the memory ran out holding.
    let long = "N".repeat(20_000);
    let light = r#"<aixm:element><aixm:GroundLightingElement gml:id="e"><aixm:location><aixm:ElevatedPoint srsName="urn:ogc:def:crs:EPSG::4326" gml:id="p"><gml:pos>52 -32</gml:pos></aixm:ElevatedPoint></aixm:location></aixm:GroundLightingElement></aixm:element>"#;
    let body = format!("<aixm:remark>{long}</aixm:remark>{}", light.repeat(200));
    let bytes = message(&feature(
        "RunwayDirectionLightSystem",
        "l",
        &[slice("RunwayDirectionLightSystem", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)],
    ));
    let out = read_within("t.xml", &bytes, &at("2026-01-15"), bytes.len() * HELD_PER_BYTE).unwrap();
    let ds = layer(&out, "t RunwayDirectionLightSystem");
    let kept = ds.features.len();
    assert!(kept > 0 && kept < 200, "{kept}");
    assert!((0..kept).all(|r| value(ds, r, "remark") == Value::Text(long.clone())));
    let left_out = 200 - kept;
    assert!(
        said(&out).iter().any(|m| m == &format!("{left_out} rows left out: the memory set aside for the read ran out holding rows")),
        "{:?}",
        said(&out)
    );
}

#[test]
fn a_read_says_what_it_is_doing_as_it_goes_and_reads_the_same() {
    let opts = at("2026-01-15");
    let mut said_so: Vec<String> = Vec::new();
    let out = read_reporting("donlon-aixm.xml", DONLON, &opts, &Limits::WEB, &mut |s| {
        said_so.push(s.to_string());
        true
    })
    .unwrap();
    // The same layers as a read that says nothing.
    let quiet = read("donlon-aixm.xml", DONLON, &opts).unwrap();
    assert_eq!(
        out.iter().map(|(d, _)| (&d.name, d.features.len())).collect::<Vec<_>>(),
        quiet.iter().map(|(d, _)| (&d.name, d.features.len())).collect::<Vec<_>>()
    );
    assert!(said_so.first().is_some_and(|s| s.starts_with("Found ") && s.ends_with(" members: reading their time slices")), "{said_so:?}");
    // Every PROGRESS_EVERY members, a count of those whose time slices it has read.
    let members = said_so[0].strip_prefix("Found ").and_then(|s| s.split(' ').next()).and_then(|n| n.parse::<usize>().ok()).unwrap();
    let indexed: Vec<&String> = said_so.iter().filter(|s| s.starts_with("Read the time slices of ")).collect();
    assert_eq!(indexed.len(), (members - 1) / PROGRESS_EVERY, "{said_so:?}");
    assert_eq!(
        indexed.first().map(|s| s.as_str()),
        Some(format!("Read the time slices of {PROGRESS_EVERY} of {members} members").as_str())
    );
    let n = said_so.iter().find_map(|s| s.strip_prefix("Reading ")?.strip_suffix(" features at the date")?.parse::<usize>().ok()).unwrap();
    // Every PROGRESS_EVERY features read, a count of them.
    let counts: Vec<&String> = said_so.iter().filter(|s| s.starts_with("Read ") && s.ends_with(" features at the date")).collect();
    assert_eq!(counts.len(), (n - 1) / PROGRESS_EVERY, "{said_so:?}");
    assert_eq!(counts.first().map(|s| s.as_str()), Some(format!("Read {PROGRESS_EVERY} of {n} features at the date").as_str()));
    // Then, after each layer but the last, how many have their columns, and within a layer every
    // PROGRESS_EVERY rows.
    let columns = said_so.iter().position(|s| s == "Making the layers' columns").unwrap();
    let layers = quiet.len();
    let made: Vec<String> = (1..layers).map(|i| format!("Made the columns of {i} of {layers} layers")).collect();
    let (within, after): (Vec<&String>, Vec<&String>) =
        said_so[columns + 1..].iter().partition(|s| s.starts_with("Making the columns of layer "));
    assert_eq!(after.into_iter().cloned().collect::<Vec<_>>(), made, "{said_so:?}");
    let rows = |i: usize| quiet.get(i).map_or(0, |(d, _)| d.features.len());
    let expected: usize = (0..layers).map(|i| 2 * ((rows(i).max(1) - 1) / PROGRESS_EVERY)).sum();
    assert!(expected > 0);
    assert_eq!(within.len(), expected, "{said_so:?}");
    let big = (0..layers).find(|&i| rows(i) > PROGRESS_EVERY).unwrap();
    for doing in ["read", "made"] {
        let line = format!("Making the columns of layer {} of {layers}: {doing} {PROGRESS_EVERY} of {} rows", big + 1, rows(big));
        assert!(within.iter().any(|s| **s == line), "{said_so:?}");
    }
    // A file refused before it is read says nothing.
    let mut nothing = Vec::new();
    let small = Limits { max_file_bytes: 10, ..Limits::WEB };
    assert!(
        read_reporting("donlon-aixm.xml", DONLON, &opts, &small, &mut |s| {
            nothing.push(s.to_string());
            true
        })
        .is_err()
    );
    assert!(nothing.is_empty());
}

#[test]
fn a_progress_report_that_cant_be_given_stops_the_read() {
    // The callback says stop at its first report and at its second: the read ends there, with an
    // error, and reports nothing more.
    let opts = at("2026-01-15");
    for stop_at in [1, 2] {
        let mut reports = 0;
        let e = read_reporting("donlon-aixm.xml", DONLON, &opts, &Limits::WEB, &mut |_| {
            reports += 1;
            reports < stop_at
        })
        .unwrap_err()
        .to_string();
        assert_eq!(e, "donlon-aixm.xml: the read was stopped");
        assert_eq!(reports, stop_at);
    }
    // Never stopped, it reads to the end.
    assert!(read_reporting("donlon-aixm.xml", DONLON, &opts, &Limits::WEB, &mut |_| true).is_ok());
}

#[test]
fn a_read_stopped_while_it_reads_time_slices_or_makes_columns_ends_there() {
    // Stopped at the first count of members whose time slices are read: it reads no features at
    // the date. Stopped at the first layer made: it makes no more.
    let opts = at("2026-01-15");
    for (stop, not_after) in [
        ("Read the time slices of ", "Reading "),
        ("Made the columns of ", "Made the columns of 2 "),
        // Within a layer's rows (the Donlon sample's sixth layer is the first of more than
        // PROGRESS_EVERY): it makes no more of them, nor that layer.
        ("Making the columns of layer ", "Made the columns of 6 "),
    ] {
        let mut said_so: Vec<String> = Vec::new();
        let e = read_reporting("donlon-aixm.xml", DONLON, &opts, &Limits::WEB, &mut |s| {
            said_so.push(s.to_string());
            !s.starts_with(stop)
        })
        .unwrap_err()
        .to_string();
        assert_eq!(e, "donlon-aixm.xml: the read was stopped");
        assert!(said_so.last().is_some_and(|s| s.starts_with(stop)), "{said_so:?}");
        assert!(!said_so.iter().any(|s| s.starts_with(not_after)), "{said_so:?}");
    }
}

#[test]
fn many_slices_under_long_local_namespaces_all_parse() {
    // A feature declares a long namespace of its own and has many time slices: the namespaces in
    // scope are written out for each slice, more than the parser's budget for a file this size,
    // and less than the copying wrapping slices may do. That writing is counted on its own, so
    // every slice is kept and the feature parses.
    let per = 400;
    let uri = format!("urn:example:{}", "u".repeat(37_000));
    let slices: Vec<String> = (1..=per)
        .map(|s| {
            let body = if s == per { named_point("P") } else { String::new() };
            slice("DesignatedPoint", "BASELINE", s, 0, &period("2025-01-01T00:00:00Z", None), &body)
        })
        .collect();
    let members = point("p", &slices).replacen("<aixm:DesignatedPoint ", &format!(r#"<aixm:DesignatedPoint xmlns:loc="{uri}" "#), 1);
    let bytes = message(&members);
    let written = per as usize * (NS.len() + uri.len());
    assert!(written as u64 > crate::xml::namespace_budget(bytes.len()), "{written} {}", bytes.len());
    assert!(written < MIN_WRAP_WORK, "{written}");
    let out = read("t.xml", &bytes, &at("2026-01-15")).unwrap_or_else(|e| panic!("{e}"));
    let ds = layer(&out, "t DesignatedPoint");
    assert_eq!(ds.features.len(), 1);
    assert_eq!(value(ds, 0, "name"), Value::Text("P".into()));
    assert!(said(&out).is_empty(), "{:?}", said(&out));
}

#[test]
fn a_table_is_made_from_a_nearly_full_pool_when_its_rows_fit() {
    // A point with a long remark is read first, then lines of dense coordinates fill the pool to
    // within what one of them takes. Making the point's table moves its values into it: it grows by
    // a row's slots, not by the remark again, so the table is made.
    let remark = "R".repeat(100_000);
    let first = point(
        "big",
        &[slice(
            "DesignatedPoint",
            "BASELINE",
            1,
            0,
            &period("2025-01-01T00:00:00Z", None),
            &(named_point("BIG") + &format!("<aixm:remark>{remark}</aixm:remark>")),
        )],
    );
    let list = "0 0 ".repeat(2_000);
    let line = |i: usize| {
        let body = format!(
            r#"<aixm:designator>L{i}</aixm:designator><aixm:centreline><aixm:Curve srsName="urn:ogc:def:crs:EPSG::4326" gml:id="c"><gml:segments><gml:LineStringSegment><gml:posList>{list}</gml:posList></gml:LineStringSegment></gml:segments></aixm:Curve></aixm:centreline>"#
        );
        feature("Runway", &format!("r{i}"), &[slice("Runway", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)])
    };
    let members = first + &(0..100).map(line).collect::<String>();
    let bytes = message(&members);
    let out = read_within("t.xml", &bytes, &at("2026-01-15"), bytes.len() * HELD_PER_BYTE).unwrap();
    let notes = said(&out);
    // The pool did fill: not every line kept its shape.
    let runways = layer(&out, "t Runway");
    assert!(runways.features.iter().any(|f| f.geometry.is_none()), "{notes:?}");
    let ds = layer(&out, "t DesignatedPoint");
    assert_eq!(ds.features.len(), 1, "{notes:?}");
    assert_eq!(value(ds, 0, "remark"), Value::Text(remark));
    assert!(!notes.iter().any(|m| m.contains("t DesignatedPoint") && m.contains("making the table")), "{notes:?}");
}

/// A feature's properties at the date, parsed from a time slice of `kind` holding `body`, read
/// with `pool` into `layers` as the read does, its nested paths kept in `paths`; whether it had
/// something to draw.
fn read_into(kind: &str, body: &str, pool: &Pool, paths: &SharedPaths, shapes: &mut Shapes, layers: &mut Layers) -> bool {
    let text = format!(r#"<m {NS}><aixm:{kind}TimeSlice gml:id="s">{body}</aixm:{kind}TimeSlice></m>"#);
    let doc = roxmltree::Document::parse_with_options(&text, options()).unwrap();
    let props = own(elements(doc.root_element()).next().unwrap());
    let mut row = Row::default();
    row.pool = Some(pool.clone());
    row.interned = std::rc::Rc::clone(paths);
    row.set("identifier", "x".into());
    match kind {
        "Airspace" => airspace(&props, &mut row, shapes, &mut ShapeNotes::default(), layers, kind, 0, false),
        "VerticalStructure" => vertical_structure(&props, &mut row, shapes, layers, kind, 0, false),
        _ => feature_rows(&props, &mut row, shapes, layers, kind, 0, false),
    }
}

/// What the nested paths kept hold in the pool, as [`Row::path_id`] takes it.
fn in_paths(paths: &SharedPaths) -> usize {
    paths.borrow().list.iter().map(|at| 2 * at.iter().map(|(n, _)| n.len() + VALUE_OVERHEAD).sum::<usize>() + 4 * VALUE_OVERHEAD).sum()
}

#[test]
fn a_geometry_left_out_gives_back_what_its_shape_took() {
    // A feature of each way its rows are made, of a kind past the layers allowed: its rows and
    // their geometries are left out, and the pool is as it was before it was read. With room for
    // its layer, the geometry is kept and holds its positions.
    let curve = r#"<aixm:Curve srsName="urn:ogc:def:crs:EPSG::4326" gml:id="c"><gml:segments><gml:LineStringSegment><gml:posList>50 10 50 11 51 11</gml:posList></gml:LineStringSegment></gml:segments></aixm:Curve>"#;
    let surface = r#"<aixm:Surface srsName="urn:ogc:def:crs:EPSG::4326" gml:id="s"><gml:patches><gml:PolygonPatch><gml:exterior><gml:LinearRing><gml:posList>50 10 50 11 51 11 50 10</gml:posList></gml:LinearRing></gml:exterior></gml:PolygonPatch></gml:patches></aixm:Surface>"#;
    let cases = [
        ("Runway", format!("<aixm:centreline>{curve}</aixm:centreline>")),
        (
            "RunwayDirectionLightSystem",
            format!(
                r#"<aixm:element><aixm:GroundLightingElement gml:id="e"><aixm:extent>{curve}</aixm:extent></aixm:GroundLightingElement></aixm:element>"#
            ),
        ),
        (
            "VerticalStructure",
            format!(
                r#"<aixm:part><aixm:VerticalStructurePart gml:id="q"><aixm:horizontalProjection_linearExtent>{curve}</aixm:horizontalProjection_linearExtent></aixm:VerticalStructurePart></aixm:part>"#
            ),
        ),
        (
            "Airspace",
            format!(
                r#"<aixm:geometryComponent><aixm:AirspaceGeometryComponent gml:id="g"><aixm:operation>BASE</aixm:operation><aixm:theAirspaceVolume><aixm:AirspaceVolume gml:id="v"><aixm:horizontalProjection>{surface}</aixm:horizontalProjection></aixm:AirspaceVolume></aixm:theAirspaceVolume></aixm:AirspaceGeometryComponent></aixm:geometryComponent>"#
            ),
        ),
    ];
    let paths = |pool: &Pool| std::rc::Rc::new(std::cell::RefCell::new(Paths { pool: pool.clone(), ..Paths::default() }));
    for (kind, body) in cases {
        let pool = Pool::new(1 << 20);
        let mut shapes = Shapes { budget: 1_000, pool: pool.clone(), ..Shapes::default() };
        let mut layers = Layers { pool: pool.clone(), ..Layers::default() };
        for i in 0..MAX_LAYERS {
            layers.index_of(&format!("K{i}"), "");
        }
        let before = pool.left();
        let kept = paths(&pool);
        assert!(read_into(kind, &body, &pool, &kept, &mut shapes, &mut layers), "{kind}");
        assert_eq!(layers.over.len(), 1, "{kind}");
        // The nested paths its values were met under are kept for the read, kept or not.
        assert_eq!(pool.left(), before - in_paths(&kept), "{kind}");
        let before = pool.left();
        // With room for its layer, it is kept with its geometry, which holds its positions.
        let mut shapes = Shapes { budget: 1_000, pool: pool.clone(), ..Shapes::default() };
        let mut layers = Layers { pool: pool.clone(), ..Layers::default() };
        assert!(read_into(kind, &body, &pool, &kept, &mut shapes, &mut layers), "{kind}");
        let rows: usize = layers.list.iter().map(|l| l.held).sum();
        assert!(layers.list.iter().all(|l| !l.rows.is_empty() && l.rows.iter().all(|r| r.0.is_some())), "{kind}");
        assert!(before - pool.left() > rows, "{kind}: its positions are held beside its row");
    }
}

#[test]
fn a_record_family_whose_row_cant_be_copied_gives_back_its_shapes() {
    // A record of a point and a line, its row holding a long value: the line's family is a copy of
    // the record's row, which the pool can't hold, so that row is left out with its line, and only
    // the point's position stays held.
    let long = "C".repeat(1 << 20);
    let body = format!(
        r#"<aixm:element><aixm:GroundLightingElement gml:id="e"><aixm:colour>{long}</aixm:colour><aixm:location><aixm:ElevatedPoint srsName="urn:ogc:def:crs:EPSG::4326" gml:id="p"><gml:pos>52 -32</gml:pos></aixm:ElevatedPoint></aixm:location><aixm:extent><aixm:Curve srsName="urn:ogc:def:crs:EPSG::4326" gml:id="c"><gml:segments><gml:LineStringSegment><gml:posList>52 -32 53 -33</gml:posList></gml:LineStringSegment></gml:segments></aixm:Curve></aixm:extent></aixm:GroundLightingElement></aixm:element>"#
    );
    let pool = Pool::new(3 << 19);
    let paths: SharedPaths = std::rc::Rc::new(std::cell::RefCell::new(Paths { pool: pool.clone(), ..Paths::default() }));
    let mut shapes = Shapes { budget: 1_000, pool: pool.clone(), ..Shapes::default() };
    let mut layers = Layers { pool: pool.clone(), ..Layers::default() };
    assert!(read_into("RunwayDirectionLightSystem", &body, &pool, &paths, &mut shapes, &mut layers));
    assert_eq!(layers.rows_over, 1);
    assert_eq!(layers.list.iter().map(|l| l.rows.len()).sum::<usize>(), 1);
    let kept: usize = layers.list.iter().map(|l| l.held).sum();
    assert_eq!(pool.left(), (3 << 19) - kept - in_paths(&paths) - std::mem::size_of::<Coord>());
}

#[test]
fn a_pool_filled_by_a_rows_values_skips_its_shape_and_reads_the_features_after() {
    // A line of many values, read first: its row fills the pool while it is built, and its
    // positions can't be held. Its shape is skipped, and said with what filled the pool; the
    // features after it read their shapes once its slices and what its row held while built are
    // given back. The coordinates aren't blamed: they would fit.
    let values: String = (0..1500).map(|i| format!("<aixm:p{i}>x</aixm:p{i}>")).collect();
    let list = "50 10 ".repeat(100);
    let body = format!(
        r#"<aixm:designator>WIDE</aixm:designator>{values}<aixm:centreline><aixm:Curve srsName="urn:ogc:def:crs:EPSG::4326" gml:id="c"><gml:segments><gml:LineStringSegment><gml:posList>{list}</gml:posList></gml:LineStringSegment></gml:segments></aixm:Curve></aixm:centreline>"#
    );
    let wide = feature("Runway", "wide", &[slice("Runway", "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &body)]);
    let after: String =
        (0..5).map(|i| point(&format!("p{i}"), &[baseline(1, 0, "2025-01-01T00:00:00Z", None, &format!("P{i}"))])).collect();
    let bytes = message(&(wide + &after));
    let out = read_within("t.xml", &bytes, &at("2026-01-15"), bytes.len() * HELD_PER_BYTE).unwrap();
    let notes = said(&out);
    let runway = layer(&out, "t Runway");
    assert_eq!(runway.features.len(), 1, "{notes:?}");
    assert_eq!(runway.features[0].geometry, None);
    let ds = layer(&out, "t DesignatedPoint");
    assert_eq!(ds.features.len(), 5, "{notes:?}");
    assert!(ds.features.iter().all(|f| f.geometry.is_some()), "{notes:?}");
    assert!(!notes.iter().any(|m| m.contains("coordinates")), "{notes:?}");
    assert!(
        notes.iter().any(|m| m == "1 shape not read, its row kept without it: the memory set aside for the read ran out, most of it holding rows and their values"),
        "{notes:?}"
    );
    assert!(!notes.iter().any(|m| m.contains("couldn't be read")), "{notes:?}");
}

#[test]
fn the_only_row_a_feature_makes_is_its_row_not_a_copy() {
    // A point, a vertical structure of one part and a light system of one record, each of long
    // values: the pool holds its row once, not twice, and it makes one row. That row is the one
    // read, moved, not a copy beside it, so it is kept.
    let values: String = (0..200).map(|i| format!("<aixm:p{i}>{}</aixm:p{i}>", "v".repeat(300))).collect();
    let pos = r#"<aixm:ElevatedPoint srsName="urn:ogc:def:crs:EPSG::4326" gml:id="p"><gml:pos>52 -32</gml:pos></aixm:ElevatedPoint>"#;
    for (kind, body) in [
        ("DesignatedPoint", named_point("ONE")),
        (
            "VerticalStructure",
            format!(
                r#"<aixm:name>ONE</aixm:name><aixm:part><aixm:VerticalStructurePart gml:id="q"><aixm:horizontalProjection_location>{pos}</aixm:horizontalProjection_location></aixm:VerticalStructurePart></aixm:part>"#
            ),
        ),
        (
            "RunwayDirectionLightSystem",
            format!(
                r#"<aixm:name>ONE</aixm:name><aixm:element><aixm:GroundLightingElement gml:id="e"><aixm:location>{pos}</aixm:location></aixm:GroundLightingElement></aixm:element>"#
            ),
        ),
    ] {
        let bytes =
            message(&feature(kind, "one", &[slice(kind, "BASELINE", 1, 0, &period("2025-01-01T00:00:00Z", None), &(body + &values))]));
        let out = read_within("t.xml", &bytes, &at("2026-01-15"), bytes.len() * HELD_PER_BYTE).unwrap_or_else(|e| panic!("{kind}: {e}"));
        let rows: Vec<&crate::model::Feature> = out.iter().flat_map(|(d, _)| &d.features).collect();
        assert_eq!(rows.len(), 1, "{kind}: {:?}", said(&out));
        assert!(rows[0].geometry.is_some(), "{kind}: {:?}", said(&out));
        assert!(said(&out).is_empty(), "{kind}: {:?}", said(&out));
    }
}
