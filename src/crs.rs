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

/// Whether a name is OGC's CRS84, longitude first (as against EPSG:4326, latitude first).
pub fn is_crs84(name: &str) -> bool {
    let upper = name.trim().to_ascii_uppercase();
    upper.ends_with("CRS84") || upper.ends_with("CRS:84")
}

/// A coordinate system named by `srsName`, and whether its axes are latitude first.
pub fn srs(name: &str) -> Option<(Srs, bool)> {
    let n = name.trim();
    if n.to_ascii_uppercase().ends_with("CRS84") {
        return Some((Srs { code: 4326 }, false));
    }
    let code: u32 = n.rsplit([':', '/', '#']).next()?.trim().parse().ok()?;
    let crs = Srs { code };
    Some((crs, lat_first(n, crs)))
}

/// Whether coordinates named by `name`, a name of `crs`, are latitude first. `EPSG:4326` and the
/// old `…epsg.xml#4326` are longitude first; URNs and the opengis.net/def URLs follow the EPSG axis
/// order, latitude first for geographic systems, but for OGC's CRS84, longitude first by definition.
/// A compound system's order is its horizontal part's.
pub fn lat_first(name: &str, crs: Srs) -> bool {
    let up = name.trim().to_ascii_uppercase();
    (up.starts_with("URN:") || up.contains("OPENGIS.NET/DEF/CRS")) && crs.is_geographic() && !is_crs84(horizontal(name))
}

/// The horizontal system of a compound URN (`urn:ogc:def:crs,crs:EPSG::25832,crs:EPSG::5783`, its
/// first part), or the name as it is.
fn horizontal(name: &str) -> &str {
    let name = name.trim();
    match name.get(..16) {
        Some(head) if head.eq_ignore_ascii_case("urn:ogc:def:crs,") => {
            name.get(16..).and_then(|rest| rest.split(',').next()).unwrap_or(name)
        }
        _ => name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn systems_are_told_by_their_names() {
        let (c, lat) = srs("urn:ogc:def:crs:EPSG::4326").unwrap_or((Srs { code: 0 }, false));
        assert!(c.is_geographic() && lat && c.epsg() == 4326);
        assert_eq!(srs("EPSG:4326").map(|(_, lat)| lat), Some(false));
        assert_eq!(srs("http://www.opengis.net/def/crs/EPSG/0/4258").map(|(c, lat)| (c.epsg(), lat)), Some((4258, true)));
        assert_eq!(srs("urn:ogc:def:crs:OGC:1.3:CRS84").map(|(_, lat)| lat), Some(false));
        assert!(is_crs84("urn:ogc:def:crs:OGC:1.3:CRS84") && is_crs84("CRS:84") && !is_crs84("EPSG:4326"));
        // A projected system isn't longitude/latitude.
        assert_eq!(srs("urn:ogc:def:crs:EPSG::25832").map(|(c, lat)| (c.is_geographic(), lat)), Some((false, false)));
        assert!(srs("urn:ogc:def:crs:EPSG::x").is_none());
    }
}
