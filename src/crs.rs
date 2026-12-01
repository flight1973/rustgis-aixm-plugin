//! The coordinate systems a geometry's `srsName` names, as far as the reader needs them: whether it
//! is longitude/latitude, and in which order its axes come. Ported from RustGIS's `gml` module,
//! with a list of geographic systems in place of RustGIS's EPSG database.

/// A coordinate system named by an EPSG code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Srs {
    code: u32,
}

impl Srs {
    /// Whether its coordinates are longitude and latitude in degrees: one of [`GEOGRAPHIC`].
    pub fn is_geographic(self) -> bool {
        GEOGRAPHIC.contains(&self.code)
    }

    pub fn epsg(self) -> u32 {
        self.code
    }
}

/// Geographic coordinate systems (EPSG codes, from the EPSG Geodetic Parameter Dataset,
/// <https://epsg.org>) read as longitude/latitude: WGS 84 and the national and regional datums
/// aeronautical data is published in. Any other system is not read (and said).
const GEOGRAPHIC: &[u32] = &[
    4326, // WGS 84
    4979, // WGS 84 (3D)
    4322, // WGS 72
    4324, // WGS 72BE
    4269, // NAD83
    4152, // NAD83(HARN)
    4617, // NAD83(CSRS)
    4759, // NAD83(NSRS2007)
    6318, // NAD83(2011)
    4267, // NAD27
    4258, // ETRS89
    4937, // ETRS89 (3D)
    4230, // ED50
    4231, // ED87
    4314, // DHDN
    4277, // OSGB36
    4171, // RGF93
    4275, // NTF
    4289, // Amersfoort
    4313, // Belge 1972
    4149, // CH1903
    4150, // CH1903+
    4312, // MGI
    4121, // GGRS87
    4659, // ISN93
    4283, // GDA94
    7844, // GDA2020
    4202, // AGD66
    4203, // AGD84
    4167, // NZGD2000
    4272, // NZGD49
    4612, // JGD2000
    6668, // JGD2011
    4301, // Tokyo
    4737, // Korea 2000
    4674, // SIRGAS 2000
    4618, // SAD69
    4490, // CGCS2000
    4214, // Beijing 1954
    4148, // Hartebeesthoek94
];

/// Geographic systems among [`GEOGRAPHIC`] with a third axis, the ellipsoidal height.
const THREE_D: &[u32] = &[4979, 4937];

/// Whether a name is OGC's CRS84, longitude first (as against EPSG:4326, latitude first). A
/// compound system is its horizontal part's.
pub fn is_crs84(name: &str) -> bool {
    let upper = horizontal(name).to_ascii_uppercase();
    upper.ends_with("CRS84") || upper.ends_with("CRS:84")
}

/// A coordinate system named by `srsName` (a compound one by its horizontal part), and whether its
/// axes are latitude first.
pub fn srs(name: &str) -> Option<(Srs, bool)> {
    let n = horizontal(name);
    if is_crs84(n) {
        return Some((Srs { code: 4326 }, false));
    }
    let code: u32 = n.rsplit([':', '/', '#', '=']).next()?.trim().parse().ok()?;
    let crs = Srs { code };
    Some((crs, lat_first(name, crs)))
}

/// Whether coordinates named by `name`, a name of `crs`, are latitude first. The old
/// `…epsg.xml#4326` is longitude first; URNs and the opengis.net/def URLs follow the EPSG axis
/// order, latitude first for geographic systems, but for OGC's CRS84, longitude first by definition.
/// The short `EPSG:4326`, which states no axis order, is read as the AIXM GML profile's
/// `urn:ogc:def:crs:EPSG::4326` is, latitude first ([`order_assumed`] says when). A compound
/// system's order is its horizontal part's.
pub fn lat_first(name: &str, crs: Srs) -> bool {
    let up = name.trim().to_ascii_uppercase();
    (up.starts_with("URN:") || up.contains("OPENGIS.NET/DEF/CRS") || order_assumed(name)) && crs.is_geographic() && !is_crs84(name)
}

/// Whether a name states no axis order, so the order read is assumed: the short `EPSG:4326` form.
pub fn order_assumed(name: &str) -> bool {
    let n = name.trim();
    n.get(..5).is_some_and(|h| h.eq_ignore_ascii_case("EPSG:"))
        && n.get(5..).is_some_and(|c| !c.is_empty() && c.bytes().all(|b| b.is_ascii_digit()))
}

/// How many values a position has in the system `name` names: three in a geographic 3-D system or a
/// compound one (horizontal and vertical); else two.
pub fn dimension(name: &str) -> usize {
    if horizontal(name) != name.trim() {
        return 3;
    }
    match srs(name) {
        Some((crs, _)) if THREE_D.contains(&crs.code) => 3,
        _ => 2,
    }
}

/// The horizontal system of a compound one: the first part of a compound URN
/// (`urn:ogc:def:crs,crs:EPSG::25832,crs:EPSG::5783`), or of an OGC compound URL
/// (`http://www.opengis.net/def/crs-compound?1=…&2=…`); else the name as it is.
pub fn horizontal(name: &str) -> &str {
    let name = name.trim();
    if let Some(head) = name.get(..16)
        && head.eq_ignore_ascii_case("urn:ogc:def:crs,")
    {
        return name.get(16..).and_then(|rest| rest.split(',').next()).map_or(name, str::trim);
    }
    if let Some(q) = name.find("crs-compound?") {
        let query = name.get(q + "crs-compound?".len()..).unwrap_or_default();
        if let Some(first) = query.split('&').find_map(|kv| kv.strip_prefix("1=")) {
            return first.trim();
        }
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn systems_are_told_by_their_names() {
        let (c, lat) = srs("urn:ogc:def:crs:EPSG::4326").unwrap_or((Srs { code: 0 }, false));
        assert!(c.is_geographic() && lat && c.epsg() == 4326);
        assert_eq!(srs("http://www.opengis.net/def/crs/EPSG/0/4258").map(|(c, lat)| (c.epsg(), lat)), Some((4258, true)));
        assert_eq!(srs("urn:ogc:def:crs:OGC:1.3:CRS84").map(|(_, lat)| lat), Some(false));
        assert!(is_crs84("urn:ogc:def:crs:OGC:1.3:CRS84") && is_crs84("CRS:84") && !is_crs84("EPSG:4326"));
        // A projected system isn't longitude/latitude.
        assert_eq!(srs("urn:ogc:def:crs:EPSG::25832").map(|(c, lat)| (c.is_geographic(), lat)), Some((false, false)));
        assert!(srs("urn:ogc:def:crs:EPSG::x").is_none());
    }

    #[test]
    fn a_compound_system_is_its_horizontal_part() {
        let compound = "urn:ogc:def:crs,crs:EPSG::4326,crs:EPSG::5714";
        assert_eq!(srs(compound).map(|(c, lat)| (c.epsg(), lat)), Some((4326, true)));
        assert_eq!(dimension(compound), 3);
        let url = "http://www.opengis.net/def/crs-compound?1=http://www.opengis.net/def/crs/EPSG/0/4258&2=http://www.opengis.net/def/crs/EPSG/0/5783";
        assert_eq!(srs(url).map(|(c, lat)| (c.epsg(), lat)), Some((4258, true)));
        assert!(is_crs84("urn:ogc:def:crs,crs:OGC:1.3:CRS84,crs:EPSG::5714"));
        assert!(!is_crs84(compound));
        assert_eq!(dimension("urn:ogc:def:crs:EPSG::4979"), 3);
        assert_eq!(dimension("urn:ogc:def:crs:EPSG::4326"), 2);
    }

    #[test]
    fn the_short_epsg_form_is_read_latitude_first_and_said_assumed() {
        assert_eq!(srs("EPSG:4326").map(|(_, lat)| lat), Some(true));
        assert!(order_assumed("EPSG:4326") && order_assumed("epsg:4258"));
        assert!(!order_assumed("urn:ogc:def:crs:EPSG::4326") && !order_assumed("EPSG:"));
        // A projected system has no latitude to put first.
        assert_eq!(srs("EPSG:32633").map(|(_, lat)| lat), Some(false));
    }
}
