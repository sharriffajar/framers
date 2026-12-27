use core::fmt;

pub type Result<T> = core::result::Result<T, Error>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    InvalidDimension { width: u32, height: u32 },
    InvalidAlignment(usize),
    InvalidAudioSpec { nb_samples: u32, channels: u16 },
    Overflow(&'static str),
    FrameTooLarge { requested: usize, max: usize },
    InvalidPlaneIndex { index: usize, count: usize },
    InvalidRowIndex { plane: usize, row: u32, height: u32 },
    InvalidPoolCapacity(usize),
    PoolExhausted { max_capacity: usize },
    PoolMismatch { expected: u64, got: u64 },
    InvalidPoolHandle { index: u32, generation: u64 },
    StalePoolHandle { index: u32, expected: u64, got: u64 },
    DoubleFreePoolHandle { index: u32, generation: u64 },
    InvalidBufferSize { expected: usize, got: usize },
    InvalidRational { num: i64, den: i64 },
    InvalidSideData(&'static str),
    BadMagic,
    UnsupportedVersion(u8),
    UnexpectedEof,
    ChecksumMismatch { expected: u32, got: u32 },
    TrailingBytes(usize),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidDimension { width, height } => {
                write!(f, "invalid frame dimensions: {width}x{height}")
            }
            Self::InvalidAlignment(a) => {
                write!(f, "invalid alignment {a}: must be power of two in 1..=4096")
            }
            Self::InvalidAudioSpec {
                nb_samples,
                channels,
            } => write!(
                f,
                "invalid audio spec: samples={nb_samples}, channels={channels}"
            ),
            Self::Overflow(ctx) => write!(f, "arithmetic overflow during {ctx}"),
            Self::FrameTooLarge { requested, max } => {
                write!(f, "frame size {requested} exceeds limit {max}")
            }
            Self::InvalidPlaneIndex { index, count } => {
                write!(f, "plane index {index} out of range (count {count})")
            }
            Self::InvalidRowIndex { plane, row, height } => {
                write!(
                    f,
                    "row index {row} out of range for plane {plane} (height {height})"
                )
            }
            Self::InvalidPoolCapacity(c) => write!(f, "invalid pool capacity: {c}"),
            Self::PoolExhausted { max_capacity } => {
                write!(f, "buffer pool exhausted at max capacity {max_capacity}")
            }
            Self::PoolMismatch { expected, got } => {
                write!(f, "buffer pool id mismatch: expected {expected}, got {got}")
            }
            Self::InvalidPoolHandle { index, generation } => {
                write!(f, "invalid pool handle (index={index}, gen={generation})")
            }
            Self::StalePoolHandle {
                index,
                expected,
                got,
            } => write!(
                f,
                "stale pool handle at index {index}: expected gen {expected}, got {got}"
            ),
            Self::DoubleFreePoolHandle { index, generation } => {
                write!(
                    f,
                    "double free detected for pool handle (index={index}, gen={generation})"
                )
            }
            Self::InvalidBufferSize { expected, got } => {
                write!(f, "buffer size mismatch: expected {expected}, got {got}")
            }
            Self::InvalidRational { num, den } => {
                write!(f, "invalid rational {num}/{den}")
            }
            Self::InvalidSideData(msg) => write!(f, "invalid side data: {msg}"),
            Self::BadMagic => write!(f, "invalid side data magic bytes"),
            Self::UnsupportedVersion(v) => write!(f, "unsupported side data version: {v}"),
            Self::UnexpectedEof => write!(f, "unexpected end of input"),
            Self::ChecksumMismatch { expected, got } => {
                write!(
                    f,
                    "side data CRC32 mismatch: expected 0x{expected:08x}, got 0x{got:08x}"
                )
            }
            Self::TrailingBytes(n) => write!(f, "unexpected {n} trailing bytes"),
        }
    }
}

impl std::error::Error for Error {}
