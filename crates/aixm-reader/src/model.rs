//! What a read gives: layers of rows (a shape and a value for each field), and what the read says
//! of them. These are the parts of RustGIS's own data model the reader was written against, kept
//! as small as it needs; `crate::output` turns them into the GeoJSON a plugin returns.

use std::fmt;

/// A 2-D coordinate: longitude (`x`) and latitude (`y`) in degrees.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Coord {
    pub x: f64,
    pub y: f64,
}

impl Coord {
    pub const fn new(x: f64, y: f64) -> Self {
        Coord { x, y }
    }

    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
}

/// A shape: a point, points, the parts of a line, or the polygons of a surface (each its rings,
/// the exterior first).
#[derive(Clone, Debug, PartialEq)]
pub enum Geometry {
    Point(Coord),
    MultiPoint(Vec<Coord>),
    Line(Vec<Vec<Coord>>),
    Polygon(Vec<Vec<Vec<Coord>>>),
}

impl Geometry {
    pub fn kind(&self) -> GeometryType {
        match self {
            Geometry::Point(_) | Geometry::MultiPoint(_) => GeometryType::Point,
            Geometry::Line(_) => GeometryType::Polyline,
            Geometry::Polygon(_) => GeometryType::Polygon,
        }
    }

    /// How many positions it has.
    pub fn positions(&self) -> usize {
        match self {
            Geometry::Point(_) => 1,
            Geometry::MultiPoint(p) => p.len(),
            Geometry::Line(parts) => parts.iter().map(Vec::len).sum(),
            Geometry::Polygon(polys) => polys.iter().flatten().map(Vec::len).sum(),
        }
    }
}

/// The kind of shapes a layer holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GeometryType {
    Point,
    Polyline,
    Polygon,
    /// A table with no geometry.
    None,
}

/// What a column holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldType {
    Integer,
    Double,
    Text,
}

impl FieldType {
    fn is_numeric(self) -> bool {
        matches!(self, FieldType::Integer | FieldType::Double)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub name: String,
    pub ty: FieldType,
}

impl Field {
    pub fn new(name: impl Into<String>, ty: FieldType) -> Field {
        Field { name: name.into(), ty }
    }
}

/// One value of a row.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Int(i64),
    Float(f64),
    Text(String),
}

impl Value {
    /// A value read from a file's text into a field of type `ty`: empty text is null; a number
    /// is kept as an integer when it is one, else as a decimal.
    pub fn parse_file(text: &str, ty: FieldType) -> Value {
        if text.is_empty() || text.trim().eq_ignore_ascii_case("<null>") {
            return Value::Null;
        }
        if ty.is_numeric() {
            let t = text.trim();
            if ty == FieldType::Integer
                && let Ok(i) = t.parse::<i64>()
            {
                return Value::Int(i);
            }
            if let Ok(f) = t.parse::<f64>() {
                return Value::Float(f);
            }
        }
        Value::Text(text.to_string())
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Null => Ok(()),
            Value::Int(i) => write!(f, "{i}"),
            Value::Float(x) => write!(f, "{x}"),
            Value::Text(t) => f.write_str(t),
        }
    }
}

/// A row: its shape, if it has one, and a value for each field.
#[derive(Clone, Debug, PartialEq)]
pub struct Feature {
    pub geometry: Option<Geometry>,
    pub attrs: Vec<Value>,
}

/// A layer, or a table when none of its rows has a shape.
#[derive(Clone, Debug, PartialEq)]
pub struct Dataset {
    pub name: String,
    pub geometry_type: GeometryType,
    pub fields: Vec<Field>,
    pub features: Vec<Feature>,
    /// Z or M values were dropped while it was read.
    pub zm_dropped: bool,
}

impl Dataset {
    pub fn new(name: impl Into<String>, geometry_type: GeometryType, fields: Vec<Field>) -> Dataset {
        Dataset { name: name.into(), geometry_type, fields, features: Vec::new(), zm_dropped: false }
    }

    /// Adds a row, its values filled with nulls up to the fields.
    pub fn push_next(&mut self, geometry: Option<Geometry>, mut attrs: Vec<Value>) {
        attrs.resize(self.fields.len(), Value::Null);
        self.features.push(Feature { geometry, attrs });
    }
}

/// One thing a read says.
#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub text: String,
}

/// What a read says, in order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Messages(Vec<Message>);

impl Messages {
    pub fn push(&mut self, text: impl Into<String>) {
        self.0.push(Message { text: text.into() });
    }

    pub fn insert(&mut self, at: usize, text: impl Into<String>) {
        self.0.insert(at.min(self.0.len()), Message { text: text.into() });
    }
}

impl std::ops::Deref for Messages {
    type Target = [Message];

    fn deref(&self) -> &[Message] {
        &self.0
    }
}

/// What a read says of a layer (the first layer's also says what it found in the file).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReadReport {
    pub messages: Messages,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DataError {
    /// The file can't be read as it is, and why.
    Format(String),
}

impl fmt::Display for DataError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DataError::Format(why) => f.write_str(why),
        }
    }
}

pub type Result<T> = std::result::Result<T, DataError>;

/// The type of a column of text values: Integer or Double when every non-empty value is one,
/// otherwise (or with no values) Text. A number with a leading zero (an identifier) keeps its
/// column Text, as does one whose digits a Double doesn't keep, so no digit is lost.
pub fn text_type<'a>(vals: impl Iterator<Item = &'a str>) -> FieldType {
    let mut t = TextType::default();
    for v in vals {
        if t.add(v) {
            break;
        }
    }
    t.ty()
}

/// [`text_type`] worked out a value at a time, so a table's columns are typed in one pass over its
/// rows without listing each column's values.
#[derive(Clone, Copy, Default)]
pub struct TextType {
    ty: Option<FieldType>,
    /// A whole number a Double can't hold: fine in an Integer column, not in a Double one.
    whole_past_double: bool,
}

impl TextType {
    /// Takes in a value; true once the column is Text, whatever comes after.
    pub fn add(&mut self, v: &str) -> bool {
        if self.ty == Some(FieldType::Text) {
            return true;
        }
        let v = v.trim();
        if v.is_empty() {
            return false;
        }
        let t = if has_leading_zero(v) {
            FieldType::Text
        } else if let Ok(i) = v.parse::<i64>() {
            self.whole_past_double |= (i as f64) as i128 != i128::from(i);
            FieldType::Integer
        } else if double_holds(v) {
            FieldType::Double
        } else {
            FieldType::Text
        };
        self.ty = Some(match (self.ty, t) {
            (None, t) => t,
            (Some(FieldType::Text), _) | (_, FieldType::Text) => FieldType::Text,
            (Some(a), b) if a == b => a,
            _ => FieldType::Double,
        });
        self.ty == Some(FieldType::Text)
    }

    /// The column's type, from the values taken in.
    pub fn ty(&self) -> FieldType {
        match self.ty {
            Some(FieldType::Double) if self.whole_past_double => FieldType::Text,
            ty => ty.unwrap_or(FieldType::Text),
        }
    }
}

/// Whether a number's text has a leading zero (`007`), as identifiers and codes have.
fn has_leading_zero(v: &str) -> bool {
    let d = v.strip_prefix(['-', '+']).unwrap_or(v);
    d.len() > 1 && d.starts_with('0') && d.as_bytes().get(1).is_some_and(u8::is_ascii_digit)
}

/// Whether text is a number written in digits (`-12.5`, `1e3`) that a Double holds without losing
/// any of them: at most 15 significant digits. `inf`, `NaN` and the like aren't.
fn double_holds(v: &str) -> bool {
    let body = v.strip_prefix(['-', '+']).unwrap_or(v);
    let (mantissa, exponent) = match body.split_once(['e', 'E']) {
        Some((m, e)) => (m, Some(e)),
        None => (body, None),
    };
    let (whole, frac) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits_only = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if whole.is_empty() && frac.is_empty() || !digits_only(whole) || !digits_only(frac) {
        return false;
    }
    if let Some(e) = exponent {
        let e = e.strip_prefix(['-', '+']).unwrap_or(e);
        if e.is_empty() || !digits_only(e) {
            return false;
        }
    }
    let significant = whole.trim_start_matches('0').len() + frac.len();
    let significant = if whole.trim_start_matches('0').is_empty() { frac.trim_start_matches('0').len() } else { significant };
    significant <= 15 && v.parse::<f64>().is_ok_and(f64::is_finite)
}

/// The kind of shape most of a layer's rows have, or none when no row has one.
pub fn dominant_type(ds: &Dataset) -> GeometryType {
    let mut counts = [0usize; 3];
    for g in ds.features.iter().filter_map(|f| f.geometry.as_ref()) {
        match g.kind() {
            GeometryType::Point => counts[0] += 1,
            GeometryType::Polyline => counts[1] += 1,
            GeometryType::Polygon => counts[2] += 1,
            GeometryType::None => {}
        }
    }
    match counts.iter().enumerate().max_by_key(|(_, n)| **n) {
        Some((_, 0)) | None => GeometryType::None,
        Some((0, _)) => GeometryType::Point,
        Some((1, _)) => GeometryType::Polyline,
        Some(_) => GeometryType::Polygon,
    }
}

/// What a read says when it drops Z or M values, from `features` of them when counted.
pub fn zm_note(features: Option<u64>) -> String {
    let what = match features {
        Some(1) => "1 feature had Z or M values (heights or measures), which were".to_string(),
        Some(n) => format!("{n} features had Z or M values (heights or measures), which were"),
        None => "its Z or M values (heights or measures) were".to_string(),
    };
    format!("{what} dropped: the layers keep x and y only")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_are_typed_from_their_values() {
        assert_eq!(text_type(["1", "20", ""].into_iter()), FieldType::Integer);
        assert_eq!(text_type(["1", "2.5"].into_iter()), FieldType::Double);
        assert_eq!(text_type(["1", "x"].into_iter()), FieldType::Text);
        // Identifiers keep their leading zeros; words that parse as numbers aren't numbers.
        assert_eq!(text_type(["007", "1"].into_iter()), FieldType::Text);
        assert_eq!(text_type(["inf"].into_iter()), FieldType::Text);
        assert_eq!(text_type(["NaN"].into_iter()), FieldType::Text);
        // More digits than a Double keeps.
        assert_eq!(text_type(["0.12345678901234567891"].into_iter()), FieldType::Text);
        assert_eq!(text_type(["1e3", "-0.5"].into_iter()), FieldType::Double);
        assert_eq!(text_type(std::iter::empty()), FieldType::Text);
        assert_eq!(Value::parse_file("30", FieldType::Integer), Value::Int(30));
        assert_eq!(Value::parse_file("2.5", FieldType::Double), Value::Float(2.5));
        assert_eq!(Value::parse_file("", FieldType::Text), Value::Null);
        assert_eq!(Value::parse_file(" a ", FieldType::Text), Value::Text(" a ".into()));
    }
}
