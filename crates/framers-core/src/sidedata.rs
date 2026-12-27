use std::collections::BTreeMap;

use crate::error::{Error, Result};
use crate::rational::Rational;

pub const SIDE_DATA_MAGIC: [u8; 4] = *b"FRSD";
pub const SIDE_DATA_VERSION: u8 = 1;
const MAX_PAYLOAD_LEN: usize = 16 * 1024 * 1024;
const MAX_ENTRIES: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum SideDataKind {
    MasteringDisplayMetadata = 1,
    ContentLightLevel = 2,
    DisplayMatrix = 3,
    Timecode = 4,
    A53ClosedCaptions = 5,
    IccProfile = 6,
    ColorInfo = 7,
    SphericalMapping = 8,
    UserData = 9,
}

impl SideDataKind {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            1 => Some(Self::MasteringDisplayMetadata),
            2 => Some(Self::ContentLightLevel),
            3 => Some(Self::DisplayMatrix),
            4 => Some(Self::Timecode),
            5 => Some(Self::A53ClosedCaptions),
            6 => Some(Self::IccProfile),
            7 => Some(Self::ColorInfo),
            8 => Some(Self::SphericalMapping),
            9 => Some(Self::UserData),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::MasteringDisplayMetadata => "mastering_display_metadata",
            Self::ContentLightLevel => "content_light_level",
            Self::DisplayMatrix => "display_matrix",
            Self::Timecode => "timecode",
            Self::A53ClosedCaptions => "a53_closed_captions",
            Self::IccProfile => "icc_profile",
            Self::ColorInfo => "color_info",
            Self::SphericalMapping => "spherical_mapping",
            Self::UserData => "user_data",
        }
    }
}

/// SMPTE ST 2086 Mastering Display Color Volume metadata.
/// Primaries ordered `[R, G, B]`, each `[x, y]` in chromaticity coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MasteringDisplayMetadata {
    pub display_primaries: [[Rational; 2]; 3],
    pub white_point: [Rational; 2],
    pub min_luminance: Rational,
    pub max_luminance: Rational,
    pub has_primaries: bool,
    pub has_luminance: bool,
}

impl MasteringDisplayMetadata {
    /// Standard BT.2020 D65 1000-nit mastering display preset.
    pub fn bt2020_1000nit() -> Self {
        Self {
            display_primaries: [
                [
                    Rational::new_unchecked(35400, 50000),
                    Rational::new_unchecked(14600, 50000),
                ],
                [
                    Rational::new_unchecked(8500, 50000),
                    Rational::new_unchecked(39850, 50000),
                ],
                [
                    Rational::new_unchecked(6550, 50000),
                    Rational::new_unchecked(2300, 50000),
                ],
            ],
            white_point: [
                Rational::new_unchecked(15635, 50000),
                Rational::new_unchecked(16450, 50000),
            ],
            min_luminance: Rational::new_unchecked(50, 10000),
            max_luminance: Rational::new_unchecked(10_000_000, 10000),
            has_primaries: true,
            has_luminance: true,
        }
    }

    /// Standard Display P3 D65 1000-nit mastering display preset.
    pub fn p3_d65_1000nit() -> Self {
        Self {
            display_primaries: [
                [
                    Rational::new_unchecked(34000, 50000),
                    Rational::new_unchecked(16000, 50000),
                ],
                [
                    Rational::new_unchecked(13250, 50000),
                    Rational::new_unchecked(34500, 50000),
                ],
                [
                    Rational::new_unchecked(7500, 50000),
                    Rational::new_unchecked(3000, 50000),
                ],
            ],
            white_point: [
                Rational::new_unchecked(15635, 50000),
                Rational::new_unchecked(16450, 50000),
            ],
            min_luminance: Rational::new_unchecked(50, 10000),
            max_luminance: Rational::new_unchecked(10_000_000, 10000),
            has_primaries: true,
            has_luminance: true,
        }
    }

    pub fn min_luminance_cd_m2(&self) -> f64 {
        self.min_luminance.to_f64()
    }

    pub fn max_luminance_cd_m2(&self) -> f64 {
        self.max_luminance.to_f64()
    }
}

/// CTA-861.3 Content Light Level metadata (cd/m^2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ContentLightLevel {
    pub max_cll: u32,
    pub max_fall: u32,
}

/// 3x3 fixed-point display transformation matrix (row-major).
/// Entries `[0,1,3,4]` use 16.16 fixed-point; `[2,5,8]` use 2.30; `[6,7]` use 16.16.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DisplayMatrix {
    pub entries: [i32; 9],
}

impl DisplayMatrix {
    pub const fn identity() -> Self {
        Self {
            entries: [1 << 16, 0, 0, 0, 1 << 16, 0, 0, 0, 1 << 30],
        }
    }

    pub fn from_rotation_degrees(deg: i32) -> Self {
        let rad = (deg as f64).to_radians();
        let c = (rad.cos() * 65536.0).round() as i32;
        let s = (rad.sin() * 65536.0).round() as i32;
        Self {
            entries: [c, -s, 0, s, c, 0, 0, 0, 1 << 30],
        }
    }

    pub fn flip(mut self, horizontal: bool, vertical: bool) -> Self {
        if horizontal {
            self.entries[0] = self.entries[0].saturating_neg();
            self.entries[3] = self.entries[3].saturating_neg();
            self.entries[6] = self.entries[6].saturating_neg();
        }
        if vertical {
            self.entries[1] = self.entries[1].saturating_neg();
            self.entries[4] = self.entries[4].saturating_neg();
            self.entries[7] = self.entries[7].saturating_neg();
        }
        self
    }

    /// Extracts the rotation angle in degrees in `[-180.0, 180.0]`.
    pub fn rotation_degrees(&self) -> f64 {
        let scale_x = ((self.entries[0] as f64).powi(2) + (self.entries[3] as f64).powi(2)).sqrt();
        let scale_y = ((self.entries[1] as f64).powi(2) + (self.entries[4] as f64).powi(2)).sqrt();
        if scale_x == 0.0 || scale_y == 0.0 {
            return 0.0;
        }
        let cos_a = self.entries[0] as f64 / scale_x;
        let sin_a = self.entries[3] as f64 / scale_x;
        sin_a.atan2(cos_a).to_degrees()
    }
}

impl Default for DisplayMatrix {
    fn default() -> Self {
        Self::identity()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timecode {
    pub hours: u8,
    pub minutes: u8,
    pub seconds: u8,
    pub frames: u8,
    pub drop_frame: bool,
    pub frame_rate: Rational,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct A53ClosedCaptions {
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IccProfile {
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ColorPrimaries {
    Unspecified = 0,
    Bt709 = 1,
    Bt470m = 4,
    Bt470bg = 5,
    Smpte170m = 6,
    Smpte240m = 7,
    Film = 8,
    Bt2020 = 9,
    Smpte431 = 11,
    Smpte432 = 12,
}

impl ColorPrimaries {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Unspecified),
            1 => Some(Self::Bt709),
            4 => Some(Self::Bt470m),
            5 => Some(Self::Bt470bg),
            6 => Some(Self::Smpte170m),
            7 => Some(Self::Smpte240m),
            8 => Some(Self::Film),
            9 => Some(Self::Bt2020),
            11 => Some(Self::Smpte431),
            12 => Some(Self::Smpte432),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Unspecified => "unspecified",
            Self::Bt709 => "bt709",
            Self::Bt470m => "bt470m",
            Self::Bt470bg => "bt470bg",
            Self::Smpte170m => "smpte170m",
            Self::Smpte240m => "smpte240m",
            Self::Film => "film",
            Self::Bt2020 => "bt2020",
            Self::Smpte431 => "smpte431",
            Self::Smpte432 => "smpte432",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ColorTransfer {
    Unspecified = 0,
    Bt709 = 1,
    Gamma22 = 4,
    Gamma28 = 5,
    Smpte170m = 6,
    Linear = 8,
    Iec6196621 = 13,
    Bt2020_10 = 14,
    Bt2020_12 = 15,
    Smpte2084 = 16,
    AribStdB67 = 18,
}

impl ColorTransfer {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Unspecified),
            1 => Some(Self::Bt709),
            4 => Some(Self::Gamma22),
            5 => Some(Self::Gamma28),
            6 => Some(Self::Smpte170m),
            8 => Some(Self::Linear),
            13 => Some(Self::Iec6196621),
            14 => Some(Self::Bt2020_10),
            15 => Some(Self::Bt2020_12),
            16 => Some(Self::Smpte2084),
            18 => Some(Self::AribStdB67),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Unspecified => "unspecified",
            Self::Bt709 => "bt709",
            Self::Gamma22 => "gamma22",
            Self::Gamma28 => "gamma28",
            Self::Smpte170m => "smpte170m",
            Self::Linear => "linear",
            Self::Iec6196621 => "iec61966-2-1",
            Self::Bt2020_10 => "bt2020-10",
            Self::Bt2020_12 => "bt2020-12",
            Self::Smpte2084 => "smpte2084",
            Self::AribStdB67 => "arib-std-b67",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ColorSpace {
    Unspecified = 0,
    Rgb = 1,
    Bt709 = 2,
    Smpte170m = 6,
    Bt2020Ncl = 9,
    Bt2020Cl = 10,
    Ictcp = 14,
}

impl ColorSpace {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Unspecified),
            1 => Some(Self::Rgb),
            2 => Some(Self::Bt709),
            6 => Some(Self::Smpte170m),
            9 => Some(Self::Bt2020Ncl),
            10 => Some(Self::Bt2020Cl),
            14 => Some(Self::Ictcp),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Unspecified => "unspecified",
            Self::Rgb => "rgb",
            Self::Bt709 => "bt709",
            Self::Smpte170m => "smpte170m",
            Self::Bt2020Ncl => "bt2020nc",
            Self::Bt2020Cl => "bt2020c",
            Self::Ictcp => "ictcp",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ColorRange {
    Unspecified = 0,
    Limited = 1,
    Full = 2,
}

impl ColorRange {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Unspecified),
            1 => Some(Self::Limited),
            2 => Some(Self::Full),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Unspecified => "unspecified",
            Self::Limited => "tv",
            Self::Full => "pc",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorInfo {
    pub primaries: ColorPrimaries,
    pub transfer: ColorTransfer,
    pub matrix: ColorSpace,
    pub range: ColorRange,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum SphericalProjection {
    Equirectangular = 0,
    Cubemap = 1,
    EquirectangularTile = 2,
}

impl SphericalProjection {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Equirectangular),
            1 => Some(Self::Cubemap),
            2 => Some(Self::EquirectangularTile),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Equirectangular => "equirectangular",
            Self::Cubemap => "cubemap",
            Self::EquirectangularTile => "tiled_equirectangular",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SphericalMapping {
    pub projection: SphericalProjection,
    pub yaw: f64,
    pub pitch: f64,
    pub roll: f64,
    pub bound_left: u32,
    pub bound_top: u32,
    pub bound_right: u32,
    pub bound_bottom: u32,
    pub padding: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserData {
    pub id: [u8; 16],
    pub payload: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SideData {
    MasteringDisplayMetadata(MasteringDisplayMetadata),
    ContentLightLevel(ContentLightLevel),
    DisplayMatrix(DisplayMatrix),
    Timecode(Timecode),
    A53ClosedCaptions(A53ClosedCaptions),
    IccProfile(IccProfile),
    ColorInfo(ColorInfo),
    SphericalMapping(SphericalMapping),
    UserData(UserData),
}

impl SideData {
    pub const fn kind(&self) -> SideDataKind {
        match self {
            Self::MasteringDisplayMetadata(_) => SideDataKind::MasteringDisplayMetadata,
            Self::ContentLightLevel(_) => SideDataKind::ContentLightLevel,
            Self::DisplayMatrix(_) => SideDataKind::DisplayMatrix,
            Self::Timecode(_) => SideDataKind::Timecode,
            Self::A53ClosedCaptions(_) => SideDataKind::A53ClosedCaptions,
            Self::IccProfile(_) => SideDataKind::IccProfile,
            Self::ColorInfo(_) => SideDataKind::ColorInfo,
            Self::SphericalMapping(_) => SideDataKind::SphericalMapping,
            Self::UserData(_) => SideDataKind::UserData,
        }
    }

    pub fn encoded_payload_len(&self) -> usize {
        match self {
            Self::MasteringDisplayMetadata(_) => 1 + 10 * 16,
            Self::ContentLightLevel(_) => 8,
            Self::DisplayMatrix(_) => 9 * 4,
            Self::Timecode(_) => 5 + 16,
            Self::A53ClosedCaptions(cc) => 4 + cc.data.len(),
            Self::IccProfile(icc) => 4 + icc.data.len(),
            Self::ColorInfo(_) => 4,
            Self::SphericalMapping(_) => 1 + 3 * 8 + 5 * 4,
            Self::UserData(ud) => 16 + 4 + ud.payload.len(),
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.encoded_payload_len());
        self.encode_payload(&mut out);
        out
    }

    fn encode_payload(&self, out: &mut Vec<u8>) {
        match self {
            Self::MasteringDisplayMetadata(m) => {
                let flags = (m.has_primaries as u8) | ((m.has_luminance as u8) << 1);
                out.push(flags);
                for p in &m.display_primaries {
                    write_rational(out, p[0]);
                    write_rational(out, p[1]);
                }
                write_rational(out, m.white_point[0]);
                write_rational(out, m.white_point[1]);
                write_rational(out, m.min_luminance);
                write_rational(out, m.max_luminance);
            }
            Self::ContentLightLevel(c) => {
                out.extend_from_slice(&c.max_cll.to_le_bytes());
                out.extend_from_slice(&c.max_fall.to_le_bytes());
            }
            Self::DisplayMatrix(m) => {
                for &v in &m.entries {
                    out.extend_from_slice(&v.to_le_bytes());
                }
            }
            Self::Timecode(t) => {
                out.push(t.hours);
                out.push(t.minutes);
                out.push(t.seconds);
                out.push(t.frames);
                out.push(t.drop_frame as u8);
                write_rational(out, t.frame_rate);
            }
            Self::A53ClosedCaptions(cc) => {
                out.extend_from_slice(&(cc.data.len() as u32).to_le_bytes());
                out.extend_from_slice(&cc.data);
            }
            Self::IccProfile(icc) => {
                out.extend_from_slice(&(icc.data.len() as u32).to_le_bytes());
                out.extend_from_slice(&icc.data);
            }
            Self::ColorInfo(ci) => {
                out.push(ci.primaries as u8);
                out.push(ci.transfer as u8);
                out.push(ci.matrix as u8);
                out.push(ci.range as u8);
            }
            Self::SphericalMapping(sm) => {
                out.push(sm.projection as u8);
                out.extend_from_slice(&sm.yaw.to_le_bytes());
                out.extend_from_slice(&sm.pitch.to_le_bytes());
                out.extend_from_slice(&sm.roll.to_le_bytes());
                out.extend_from_slice(&sm.bound_left.to_le_bytes());
                out.extend_from_slice(&sm.bound_top.to_le_bytes());
                out.extend_from_slice(&sm.bound_right.to_le_bytes());
                out.extend_from_slice(&sm.bound_bottom.to_le_bytes());
                out.extend_from_slice(&sm.padding.to_le_bytes());
            }
            Self::UserData(ud) => {
                out.extend_from_slice(&ud.id);
                out.extend_from_slice(&(ud.payload.len() as u32).to_le_bytes());
                out.extend_from_slice(&ud.payload);
            }
        }
    }

    fn decode_payload(kind: SideDataKind, data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        let item = match kind {
            SideDataKind::MasteringDisplayMetadata => {
                let flags = r.read_u8()?;
                if flags > 0b11 {
                    return Err(Error::InvalidSideData("invalid mastering display flags"));
                }
                let mut display_primaries = [[Rational::ZERO; 2]; 3];
                for p in &mut display_primaries {
                    p[0] = r.read_rational()?;
                    p[1] = r.read_rational()?;
                }
                let white_point = [r.read_rational()?, r.read_rational()?];
                let min_luminance = r.read_rational()?;
                let max_luminance = r.read_rational()?;
                Self::MasteringDisplayMetadata(MasteringDisplayMetadata {
                    display_primaries,
                    white_point,
                    min_luminance,
                    max_luminance,
                    has_primaries: (flags & 1) != 0,
                    has_luminance: (flags & 2) != 0,
                })
            }
            SideDataKind::ContentLightLevel => Self::ContentLightLevel(ContentLightLevel {
                max_cll: r.read_u32()?,
                max_fall: r.read_u32()?,
            }),
            SideDataKind::DisplayMatrix => {
                let mut entries = [0i32; 9];
                for slot in &mut entries {
                    *slot = r.read_i32()?;
                }
                Self::DisplayMatrix(DisplayMatrix { entries })
            }
            SideDataKind::Timecode => {
                let hours = r.read_u8()?;
                let minutes = r.read_u8()?;
                let seconds = r.read_u8()?;
                let frames = r.read_u8()?;
                let drop_byte = r.read_u8()?;
                if drop_byte > 1 {
                    return Err(Error::InvalidSideData("invalid timecode drop_frame byte"));
                }
                let frame_rate = r.read_rational()?;
                if hours > 23 || minutes > 59 || seconds > 59 {
                    return Err(Error::InvalidSideData("timecode field out of range"));
                }
                Self::Timecode(Timecode {
                    hours,
                    minutes,
                    seconds,
                    frames,
                    drop_frame: drop_byte == 1,
                    frame_rate,
                })
            }
            SideDataKind::A53ClosedCaptions => {
                let len = r.read_u32()? as usize;
                let data = r.read_bytes(len)?.to_vec();
                Self::A53ClosedCaptions(A53ClosedCaptions { data })
            }
            SideDataKind::IccProfile => {
                let len = r.read_u32()? as usize;
                let data = r.read_bytes(len)?.to_vec();
                Self::IccProfile(IccProfile { data })
            }
            SideDataKind::ColorInfo => {
                let primaries = ColorPrimaries::from_u8(r.read_u8()?)
                    .ok_or(Error::InvalidSideData("unknown color primaries"))?;
                let transfer = ColorTransfer::from_u8(r.read_u8()?)
                    .ok_or(Error::InvalidSideData("unknown color transfer"))?;
                let matrix = ColorSpace::from_u8(r.read_u8()?)
                    .ok_or(Error::InvalidSideData("unknown color space"))?;
                let range = ColorRange::from_u8(r.read_u8()?)
                    .ok_or(Error::InvalidSideData("unknown color range"))?;
                Self::ColorInfo(ColorInfo {
                    primaries,
                    transfer,
                    matrix,
                    range,
                })
            }
            SideDataKind::SphericalMapping => {
                let projection = SphericalProjection::from_u8(r.read_u8()?)
                    .ok_or(Error::InvalidSideData("unknown spherical projection"))?;
                let yaw = r.read_f64()?;
                let pitch = r.read_f64()?;
                let roll = r.read_f64()?;
                if !yaw.is_finite() || !pitch.is_finite() || !roll.is_finite() {
                    return Err(Error::InvalidSideData("non-finite spherical angle"));
                }
                let bound_left = r.read_u32()?;
                let bound_top = r.read_u32()?;
                let bound_right = r.read_u32()?;
                let bound_bottom = r.read_u32()?;
                let padding = r.read_u32()?;
                Self::SphericalMapping(SphericalMapping {
                    projection,
                    yaw,
                    pitch,
                    roll,
                    bound_left,
                    bound_top,
                    bound_right,
                    bound_bottom,
                    padding,
                })
            }
            SideDataKind::UserData => {
                let id_slice = r.read_bytes(16)?;
                let mut id = [0u8; 16];
                id.copy_from_slice(id_slice);
                let len = r.read_u32()? as usize;
                let payload = r.read_bytes(len)?.to_vec();
                Self::UserData(UserData { id, payload })
            }
        };
        if r.remaining() != 0 {
            return Err(Error::TrailingBytes(r.remaining()));
        }
        Ok(item)
    }

    pub fn to_json(&self) -> String {
        let mut out = String::new();
        self.write_json(&mut out);
        out
    }

    pub fn write_json(&self, out: &mut String) {
        use core::fmt::Write;
        match self {
            Self::MasteringDisplayMetadata(m) => {
                out.push_str("{\"type\":\"mastering_display_metadata\",\"has_primaries\":");
                out.push_str(if m.has_primaries { "true" } else { "false" });
                out.push_str(",\"has_luminance\":");
                out.push_str(if m.has_luminance { "true" } else { "false" });
                out.push_str(",\"red_x\":");
                m.display_primaries[0][0].write_json(out);
                out.push_str(",\"red_y\":");
                m.display_primaries[0][1].write_json(out);
                out.push_str(",\"green_x\":");
                m.display_primaries[1][0].write_json(out);
                out.push_str(",\"green_y\":");
                m.display_primaries[1][1].write_json(out);
                out.push_str(",\"blue_x\":");
                m.display_primaries[2][0].write_json(out);
                out.push_str(",\"blue_y\":");
                m.display_primaries[2][1].write_json(out);
                out.push_str(",\"white_x\":");
                m.white_point[0].write_json(out);
                out.push_str(",\"white_y\":");
                m.white_point[1].write_json(out);
                out.push_str(",\"min_luminance\":");
                m.min_luminance.write_json(out);
                out.push_str(",\"max_luminance\":");
                m.max_luminance.write_json(out);
                let _ = write!(
                    out,
                    ",\"min_cd_m2\":{:.6},\"max_cd_m2\":{:.4}}}",
                    m.min_luminance_cd_m2(),
                    m.max_luminance_cd_m2()
                );
            }
            Self::ContentLightLevel(c) => {
                let _ = write!(
                    out,
                    "{{\"type\":\"content_light_level\",\"max_cll\":{},\"max_fall\":{}}}",
                    c.max_cll, c.max_fall
                );
            }
            Self::DisplayMatrix(m) => {
                let _ = write!(
                    out,
                    "{{\"type\":\"display_matrix\",\"rotation_degrees\":{:.3},\"entries\":[{},{},{},{},{},{},{},{},{}]}}",
                    m.rotation_degrees(),
                    m.entries[0], m.entries[1], m.entries[2],
                    m.entries[3], m.entries[4], m.entries[5],
                    m.entries[6], m.entries[7], m.entries[8],
                );
            }
            Self::Timecode(t) => {
                let _ = write!(
                    out,
                    "{{\"type\":\"timecode\",\"formatted\":\"{:02}:{:02}:{:02}{}{:02}\",\"drop_frame\":{},\"frame_rate\":",
                    t.hours,
                    t.minutes,
                    t.seconds,
                    if t.drop_frame { ";" } else { ":" },
                    t.frames,
                    t.drop_frame
                );
                t.frame_rate.write_json(out);
                out.push('}');
            }
            Self::A53ClosedCaptions(cc) => {
                let _ = write!(
                    out,
                    "{{\"type\":\"a53_closed_captions\",\"size\":{}}}",
                    cc.data.len()
                );
            }
            Self::IccProfile(icc) => {
                let _ = write!(
                    out,
                    "{{\"type\":\"icc_profile\",\"size\":{}}}",
                    icc.data.len()
                );
            }
            Self::ColorInfo(ci) => {
                let _ = write!(
                    out,
                    "{{\"type\":\"color_info\",\"primaries\":\"{}\",\"transfer\":\"{}\",\"matrix\":\"{}\",\"range\":\"{}\"}}",
                    ci.primaries.name(),
                    ci.transfer.name(),
                    ci.matrix.name(),
                    ci.range.name()
                );
            }
            Self::SphericalMapping(sm) => {
                let _ = write!(
                    out,
                    "{{\"type\":\"spherical_mapping\",\"projection\":\"{}\",\"yaw\":{:.4},\"pitch\":{:.4},\"roll\":{:.4},\"bounds\":[{},{},{},{}],\"padding\":{}}}",
                    sm.projection.name(),
                    sm.yaw,
                    sm.pitch,
                    sm.roll,
                    sm.bound_left,
                    sm.bound_top,
                    sm.bound_right,
                    sm.bound_bottom,
                    sm.padding
                );
            }
            Self::UserData(ud) => {
                let _ = write!(out, "{{\"type\":\"user_data\",\"id\":\"");
                for b in &ud.id {
                    let _ = write!(out, "{b:02x}");
                }
                let _ = write!(out, "\",\"size\":{}}}", ud.payload.len());
            }
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SideDataMap {
    entries: BTreeMap<SideDataKind, SideData>,
}

impl SideDataMap {
    pub fn new() -> Self {
        Self {
            entries: BTreeMap::new(),
        }
    }

    pub fn insert(&mut self, item: SideData) -> Option<SideData> {
        self.entries.insert(item.kind(), item)
    }

    pub fn get(&self, kind: SideDataKind) -> Option<&SideData> {
        self.entries.get(&kind)
    }

    pub fn remove(&mut self, kind: SideDataKind) -> Option<SideData> {
        self.entries.remove(&kind)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&SideDataKind, &SideData)> {
        self.entries.iter()
    }

    /// Serializes all side data entries into a CRC32-protected binary packet.
    /// Format: `[FRSD:4][version:1][count:2 LE]([kind:1][len:4 LE][payload:len])*[crc32:4 LE]`
    pub fn serialize(&self) -> Vec<u8> {
        let mut total_len = 11usize;
        for item in self.entries.values() {
            total_len += 5 + item.encoded_payload_len();
        }
        let mut buf = Vec::with_capacity(total_len);
        buf.extend_from_slice(&SIDE_DATA_MAGIC);
        buf.push(SIDE_DATA_VERSION);
        buf.extend_from_slice(&(self.entries.len() as u16).to_le_bytes());

        for (&kind, item) in &self.entries {
            let payload_len = item.encoded_payload_len();
            buf.push(kind as u8);
            buf.extend_from_slice(&(payload_len as u32).to_le_bytes());
            let start = buf.len();
            item.encode_payload(&mut buf);
            debug_assert_eq!(buf.len() - start, payload_len);
        }

        let crc = crc32_ieee(&buf);
        buf.extend_from_slice(&crc.to_le_bytes());
        buf
    }

    /// Deserializes and validates a CRC32-protected binary packet.
    pub fn deserialize(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < 11 {
            return Err(Error::UnexpectedEof);
        }
        let body_len = bytes.len() - 4;
        let body = &bytes[..body_len];
        let expected_crc = u32::from_le_bytes([
            bytes[body_len],
            bytes[body_len + 1],
            bytes[body_len + 2],
            bytes[body_len + 3],
        ]);
        let actual_crc = crc32_ieee(body);
        if expected_crc != actual_crc {
            return Err(Error::ChecksumMismatch {
                expected: expected_crc,
                got: actual_crc,
            });
        }

        let mut r = Reader::new(body);
        let magic = r.read_bytes(4)?;
        if magic != SIDE_DATA_MAGIC {
            return Err(Error::BadMagic);
        }
        let version = r.read_u8()?;
        if version != SIDE_DATA_VERSION {
            return Err(Error::UnsupportedVersion(version));
        }
        let count = r.read_u16()? as usize;
        if count > MAX_ENTRIES {
            return Err(Error::InvalidSideData("too many side data entries"));
        }

        let mut map = Self::new();
        for _ in 0..count {
            let kind = SideDataKind::from_u8(r.read_u8()?)
                .ok_or(Error::InvalidSideData("unknown side data kind"))?;
            let len = r.read_u32()? as usize;
            if len > MAX_PAYLOAD_LEN {
                return Err(Error::InvalidSideData("payload exceeds maximum size"));
            }
            let payload = r.read_bytes(len)?;
            let item = SideData::decode_payload(kind, payload)?;
            if map.entries.insert(kind, item).is_some() {
                return Err(Error::InvalidSideData("duplicate side data entry"));
            }
        }

        if r.remaining() != 0 {
            return Err(Error::TrailingBytes(r.remaining()));
        }
        Ok(map)
    }

    pub fn to_json(&self) -> String {
        let mut out = String::from("[");
        for (i, (_, item)) in self.entries.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            item.write_json(&mut out);
        }
        out.push(']');
        out
    }
}

fn write_rational(out: &mut Vec<u8>, r: Rational) {
    out.extend_from_slice(&r.num.to_le_bytes());
    out.extend_from_slice(&r.den.to_le_bytes());
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    #[inline]
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    #[inline]
    fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    #[inline]
    fn read_bytes(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.pos.checked_add(n).ok_or(Error::UnexpectedEof)?;
        if end > self.data.len() {
            return Err(Error::UnexpectedEof);
        }
        let slice = &self.data[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    #[inline]
    fn read_u8(&mut self) -> Result<u8> {
        Ok(self.read_bytes(1)?[0])
    }

    #[inline]
    fn read_u16(&mut self) -> Result<u16> {
        let b = self.read_bytes(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    #[inline]
    fn read_u32(&mut self) -> Result<u32> {
        let b = self.read_bytes(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    #[inline]
    fn read_i32(&mut self) -> Result<i32> {
        let b = self.read_bytes(4)?;
        Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    #[inline]
    fn read_i64(&mut self) -> Result<i64> {
        let b = self.read_bytes(8)?;
        Ok(i64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    #[inline]
    fn read_f64(&mut self) -> Result<f64> {
        let b = self.read_bytes(8)?;
        Ok(f64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    #[inline]
    fn read_rational(&mut self) -> Result<Rational> {
        let num = self.read_i64()?;
        let den = self.read_i64()?;
        Rational::new(num, den)
    }
}

const CRC32_POLY: u32 = 0xedb8_8320;

const fn make_crc32_slice4_tables() -> [[u32; 256]; 4] {
    let mut tables = [[0u32; 256]; 4];
    let mut i = 0;
    while i < 256 {
        let mut crc = i as u32;
        let mut bit = 0;
        while bit < 8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ CRC32_POLY;
            } else {
                crc >>= 1;
            }
            bit += 1;
        }
        tables[0][i] = crc;
        i += 1;
    }
    let mut t = 1;
    while t < 4 {
        let mut i = 0;
        while i < 256 {
            let prev = tables[t - 1][i];
            tables[t][i] = (prev >> 8) ^ tables[0][(prev & 0xff) as usize];
            i += 1;
        }
        t += 1;
    }
    tables
}

static CRC32_TABLES: [[u32; 256]; 4] = make_crc32_slice4_tables();

pub fn crc32_ieee(data: &[u8]) -> u32 {
    let t0 = &CRC32_TABLES[0];
    let t1 = &CRC32_TABLES[1];
    let t2 = &CRC32_TABLES[2];
    let t3 = &CRC32_TABLES[3];

    let mut crc: u32 = 0xffff_ffff;
    let mut chunks = data.chunks_exact(4);
    for chunk in &mut chunks {
        let word = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        crc ^= word;
        crc = t3[(crc & 0xff) as usize]
            ^ t2[((crc >> 8) & 0xff) as usize]
            ^ t1[((crc >> 16) & 0xff) as usize]
            ^ t0[(crc >> 24) as usize];
    }
    for &byte in chunks.remainder() {
        crc = (crc >> 8) ^ t0[((crc ^ byte as u32) & 0xff) as usize];
    }
    !crc
}
