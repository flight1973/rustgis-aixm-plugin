//! Measuring on the WGS 84 ellipsoid: the inverse and direct geodesic problems, and the azimuthal
//! equidistant projection, solved by GeographicLib's algorithms (C. F. F. Karney, "Algorithms for
//! geodesics", Journal of Geodesy 87, 2013, <https://doi.org/10.1007/s00190-012-0578-z>), as
//! RustGIS's `rustgis-geom` solves them.

use std::sync::LazyLock;

use geographiclib_rs::{DirectGeodesic, Geodesic, InverseGeodesic};

use crate::model::Coord;

static WGS84: LazyLock<Geodesic> = LazyLock::new(Geodesic::wgs84);

/// A longitude difference (degrees) folded into −180..180.
fn wrap_lon(d: f64) -> f64 {
    let w = (d + 180.0).rem_euclid(360.0) - 180.0;
    if w.is_finite() { w } else { 0.0 }
}

/// The geodesic distance between two lon/lat points on the WGS 84 ellipsoid, in meters. NaN for a
/// coordinate that isn't finite.
pub fn wgs84_distance_m(a: Coord, b: Coord) -> f64 {
    if !a.is_finite() || !b.is_finite() {
        return f64::NAN;
    }
    let (s12, _): (f64, f64) = WGS84.inverse(a.y.clamp(-90.0, 90.0), a.x, b.y.clamp(-90.0, 90.0), b.x);
    s12
}

/// The geodesic from `a` to `b`: its length in meters, and its azimuths at `a` and at `b`
/// (degrees clockwise from north). All three NaN for a coordinate that isn't finite.
pub fn wgs84_inverse(a: Coord, b: Coord) -> (f64, f64, f64) {
    if !a.is_finite() || !b.is_finite() {
        return (f64::NAN, f64::NAN, f64::NAN);
    }
    let (s12, azi1, azi2, _): (f64, f64, f64, f64) = WGS84.inverse(a.y.clamp(-90.0, 90.0), a.x, b.y.clamp(-90.0, 90.0), b.x);
    (s12, azi1, azi2)
}

/// The point `dist_m` meters from `c` along the geodesic leaving it at `azimuth_deg` (clockwise
/// from north), and the geodesic's azimuth there. The longitude is in −180..180 as GeographicLib
/// gives it. A start, azimuth or distance that isn't finite leads nowhere: NaN.
pub fn wgs84_direct(c: Coord, azimuth_deg: f64, dist_m: f64) -> (Coord, f64) {
    if !c.is_finite() || !azimuth_deg.is_finite() || !dist_m.is_finite() {
        return (Coord::new(f64::NAN, f64::NAN), f64::NAN);
    }
    let (lat, lon, azi2): (f64, f64, f64) = WGS84.direct(c.y.clamp(-90.0, 90.0), c.x, azimuth_deg, dist_m);
    (Coord::new(lon, lat), azi2)
}

/// The azimuthal equidistant projection on the WGS 84 ellipsoid, centered on a lon/lat point:
/// distances and directions from the center are true. Coordinates are meters east and north of
/// the center (Karney 2013, section 8: a point's distance and azimuth from the center are the
/// inverse problem, and back again the direct one).
#[derive(Clone, Copy, Debug)]
pub struct Aeqd {
    lon0: f64,
    lat0: f64,
}

impl Aeqd {
    pub fn new(center: Coord) -> Self {
        if !center.is_finite() {
            return Aeqd { lon0: f64::NAN, lat0: f64::NAN };
        }
        Aeqd { lon0: center.x, lat0: center.y.clamp(-90.0, 90.0) }
    }

    /// Lon/lat (degrees) to meters from the center; NaN for coordinates that aren't finite.
    pub fn forward(&self, c: Coord) -> Coord {
        if !(self.lon0.is_finite() && self.lat0.is_finite() && c.is_finite()) {
            return Coord::new(f64::NAN, f64::NAN);
        }
        let (s12, azi1, _, _): (f64, f64, f64, f64) = WGS84.inverse(self.lat0, self.lon0, c.y.clamp(-90.0, 90.0), c.x);
        let (sa, ca) = azi1.to_radians().sin_cos();
        Coord::new(s12 * sa, s12 * ca)
    }

    /// Meters from the center to lon/lat (degrees), the longitude within 180° of the center's so a
    /// shape across the antimeridian stays in one piece; NaN for meters that aren't finite.
    pub fn inverse(&self, p: Coord) -> Coord {
        if !(self.lon0.is_finite() && self.lat0.is_finite() && p.is_finite()) {
            return Coord::new(f64::NAN, f64::NAN);
        }
        let (lat, lon): (f64, f64) = WGS84.direct(self.lat0, self.lon0, p.x.atan2(p.y).to_degrees(), p.x.hypot(p.y));
        Coord::new(self.lon0 + wrap_lon(lon - self.lon0), lat)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geodesics_go_there_and_back() {
        // GeographicLib's own example (GeodSolve): JFK to LHR, 5551.759400 km at 51.198883°.
        let (a, b) = (Coord::new(-73.8, 40.6), Coord::new(-0.5, 51.6));
        let (d, az, _) = wgs84_inverse(a, b);
        assert!((d - 5_551_759.400_319).abs() < 1e-3, "{d}");
        assert!((az - 51.198_882_845).abs() < 1e-8, "{az}");
        let (p, _) = wgs84_direct(a, az, d);
        assert!(wgs84_distance_m(p, b) < 1e-6);
        let plane = Aeqd::new(a);
        let q = plane.inverse(plane.forward(b));
        assert!(wgs84_distance_m(q, b) < 1e-6);
        assert!(wgs84_distance_m(Coord::new(f64::NAN, 0.0), b).is_nan());
        assert!(!wgs84_direct(a, f64::INFINITY, 1.0).0.is_finite());
    }
}
