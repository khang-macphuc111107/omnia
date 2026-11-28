//! Pure-Rust, zero-dependency, `0`-unsafe deterministic scientific calculator,
//! physical/systems unit converter, programmer/bitwise evaluator, and LLM VRAM/KV-cache
//! expression engine (inspired by `numbat`, `qalculate`, `fend`, and `rink`).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Maximum accepted expression length in bytes.
pub const MAX_EXPR_BYTES: usize = 8_192;
/// Maximum statements allowed in a single evaluation (`;` or `\n` separated).
pub const MAX_STATEMENTS: usize = 64;
/// Maximum parser / evaluator recursion depth.
pub const MAX_RECURSION_DEPTH: usize = 64;

/// Evaluation request payload for [`eval_request`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalcRequest {
    pub expr: String,
    pub precision: Option<usize>,
}

/// Trace entry describing an intermediate binding, computation, or conversion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalcStep {
    pub label: String,
    pub value: String,
}

/// Multi-radix programmer representation populated for finite exact integers in `i64` range.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaseRepr {
    pub dec: String,
    pub hex: String,
    pub bin: String,
    pub oct: String,
}

/// Structured evaluation envelope returned by [`eval_expression`] and [`eval_request`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalcResult {
    pub ok: bool,
    pub expr: String,
    pub value: f64,
    pub formatted: String,
    pub unit: Option<String>,
    pub bases: Option<BaseRepr>,
    pub steps: Vec<CalcStep>,
    pub variables: BTreeMap<String, f64>,
    pub error: Option<String>,
}

impl CalcResult {
    fn err(expr: &str, msg: impl Into<String>, vars: BTreeMap<String, f64>) -> Self {
        Self {
            ok: false,
            expr: expr.to_string(),
            value: 0.0,
            formatted: String::new(),
            unit: None,
            bases: None,
            steps: Vec::new(),
            variables: vars,
            error: Some(msg.into()),
        }
    }
}

/// Evaluates an expression with default display precision (`10` significant fractional digits).
#[must_use]
pub fn eval_expression(expr: &str) -> CalcResult {
    eval_request(&CalcRequest {
        expr: expr.to_string(),
        precision: None,
    })
}

/// Evaluates a [`CalcRequest`] deterministically with strict safety caps and zero panics.
#[must_use]
pub fn eval_request(req: &CalcRequest) -> CalcResult {
    let raw = req.expr.trim();
    if raw.is_empty() {
        return CalcResult::err(&req.expr, "expression is empty", BTreeMap::new());
    }
    if req.expr.len() > MAX_EXPR_BYTES {
        return CalcResult::err(
            &req.expr,
            format!(
                "expression exceeds maximum length ({} > {MAX_EXPR_BYTES} bytes)",
                req.expr.len()
            ),
            BTreeMap::new(),
        );
    }

    let precision = req.precision.unwrap_or(10).min(15);
    let tokens = match tokenize(raw) {
        Ok(t) => t,
        Err(e) => return CalcResult::err(&req.expr, e, BTreeMap::new()),
    };

    let mut env = EvalEnv {
        vars: BTreeMap::new(),
        var_exact: BTreeMap::new(),
        var_units: BTreeMap::new(),
        steps: Vec::new(),
        precision,
    };

    let mut parser = Parser::new(&tokens, &mut env, 0);
    match parser.parse_program() {
        Ok(final_val) => {
            if !final_val.num.is_finite() {
                return CalcResult::err(
                    &req.expr,
                    "result is not finite (NaN or Infinity)",
                    env.vars,
                );
            }
            let norm_num = if final_val.num == 0.0 {
                0.0
            } else {
                final_val.num
            };
            let exact_i = final_val.exact_i64.or_else(|| finite_exact_i64(norm_num));
            let bases = exact_i.map(format_bases);
            let formatted = format_value(norm_num, exact_i, final_val.unit, final_val.base_fmt, precision);
            CalcResult {
                ok: true,
                expr: req.expr.clone(),
                value: norm_num,
                formatted,
                unit: final_val.unit.map(|u| u.symbol().to_string()),
                bases,
                steps: env.steps,
                variables: env.vars,
                error: None,
            }
        }
        Err(e) => CalcResult::err(&req.expr, e, env.vars),
    }
}

/// Returns machine-readable JSON describing supported operators, constants, functions, and units.
#[must_use]
pub fn calc_capabilities_json() -> Value {
    json!({
        "engine": "omnia-core::calc_engine",
        "unsafeCode": false,
        "limits": {
            "maxExprBytes": MAX_EXPR_BYTES,
            "maxStatements": MAX_STATEMENTS,
            "maxRecursionDepth": MAX_RECURSION_DEPTH
        },
        "operators": ["+", "-", "*", "/", "%", "^", "!", "~", "&", "|", "xor", "<<", ">>", "in", "to"],
        "bases": ["dec", "hex", "bin", "oct"],
        "constants": ["pi", "e", "tau", "phi", "c", "G", "h", "kB", "NA"],
        "functions": [
            "sin", "cos", "tan", "asin", "acos", "atan", "atan2",
            "sinh", "cosh", "tanh",
            "ln", "log", "log2", "log10", "exp",
            "sqrt", "cbrt", "abs", "floor", "ceil", "round", "sign",
            "gcd", "lcm", "fact", "comb", "perm",
            "min", "max", "sum", "mean", "median", "std", "var", "clamp", "lerp",
            "shannon_entropy", "vram", "kv_cache", "bw_time", "diff", "deriv", "integrate"
        ],
        "unitDimensions": {
            "data": ["b", "B", "KB", "MB", "GB", "TB", "KiB", "MiB", "GiB", "TiB"],
            "dataRate": ["bps", "Kbps", "Mbps", "Gbps", "B/s", "KB/s", "MB/s", "GB/s"],
            "speed": ["m/s", "km/h", "mph"],
            "time": ["ns", "us", "ms", "s", "min", "h", "day"],
            "length": ["nm", "um", "mm", "cm", "m", "km", "in", "ft", "yd", "mi"],
            "mass": ["mg", "g", "kg", "t", "oz", "lb"],
            "temperature": ["C", "F", "K"],
            "energy": ["J", "kJ", "Wh", "kWh"],
            "power": ["W", "kW"],
            "angle": ["deg", "rad"]
        }
    })
}

// =========================================================================
// Units & Dimensions
// =========================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dimension {
    Data,
    DataRate,
    Speed,
    Time,
    Length,
    Mass,
    Temperature,
    Energy,
    Power,
    Angle,
}

impl Dimension {
    const fn label(self) -> &'static str {
        match self {
            Self::Data => "Data",
            Self::DataRate => "DataRate",
            Self::Speed => "Speed",
            Self::Time => "Time",
            Self::Length => "Length",
            Self::Mass => "Mass",
            Self::Temperature => "Temperature",
            Self::Energy => "Energy",
            Self::Power => "Power",
            Self::Angle => "Angle",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unit {
    // Data (base: B)
    Bit,
    Byte,
    KB,
    MB,
    GB,
    TB,
    KiB,
    MiB,
    GiB,
    TiB,
    // DataRate (base: B/s)
    Bps,
    Kbps,
    Mbps,
    Gbps,
    BytePerSec,
    KBPerSec,
    MBPerSec,
    GBPerSec,
    // Speed (base: m/s)
    MeterPerSec,
    KmPerHour,
    Mph,
    // Time (base: s)
    Ns,
    Us,
    Ms,
    Sec,
    Min,
    Hour,
    Day,
    // Length (base: m)
    Nm,
    Um,
    Mm,
    Cm,
    Meter,
    Km,
    Inch,
    Foot,
    Yard,
    Mile,
    // Mass (base: kg)
    Mg,
    Gram,
    Kg,
    Tonne,
    Oz,
    Lb,
    // Temperature (affine via K)
    Celsius,
    Fahrenheit,
    Kelvin,
    // Energy (base: J)
    Joule,
    KiloJoule,
    WattHour,
    KiloWattHour,
    // Power (base: W)
    Watt,
    KiloWatt,
    // Angle (base: rad)
    Deg,
    Rad,
}

impl Unit {
    fn parse_single(s: &str) -> Option<Self> {
        match s {
            "b" => Some(Self::Bit),
            "B" => Some(Self::Byte),
            "KB" => Some(Self::KB),
            "MB" => Some(Self::MB),
            "GB" => Some(Self::GB),
            "TB" => Some(Self::TB),
            "KiB" => Some(Self::KiB),
            "MiB" => Some(Self::MiB),
            "GiB" => Some(Self::GiB),
            "TiB" => Some(Self::TiB),
            "bps" => Some(Self::Bps),
            "Kbps" | "kbps" => Some(Self::Kbps),
            "Mbps" | "mbps" => Some(Self::Mbps),
            "Gbps" | "gbps" => Some(Self::Gbps),
            "mph" => Some(Self::Mph),
            "ns" => Some(Self::Ns),
            "us" | "\u{00b5}s" | "\u{03bc}s" => Some(Self::Us),
            "ms" => Some(Self::Ms),
            "s" => Some(Self::Sec),
            "min" => Some(Self::Min),
            "h" => Some(Self::Hour),
            "day" | "days" => Some(Self::Day),
            "nm" => Some(Self::Nm),
            "um" | "\u{00b5}m" | "\u{03bc}m" => Some(Self::Um),
            "mm" => Some(Self::Mm),
            "cm" => Some(Self::Cm),
            "m" => Some(Self::Meter),
            "km" => Some(Self::Km),
            "in" => Some(Self::Inch),
            "ft" => Some(Self::Foot),
            "yd" => Some(Self::Yard),
            "mi" => Some(Self::Mile),
            "mg" => Some(Self::Mg),
            "g" => Some(Self::Gram),
            "kg" => Some(Self::Kg),
            "t" => Some(Self::Tonne),
            "oz" => Some(Self::Oz),
            "lb" => Some(Self::Lb),
            "C" => Some(Self::Celsius),
            "F" => Some(Self::Fahrenheit),
            "K" => Some(Self::Kelvin),
            "J" => Some(Self::Joule),
            "kJ" => Some(Self::KiloJoule),
            "Wh" => Some(Self::WattHour),
            "kWh" => Some(Self::KiloWattHour),
            "W" => Some(Self::Watt),
            "kW" => Some(Self::KiloWatt),
            "deg" => Some(Self::Deg),
            "rad" => Some(Self::Rad),
            _ => None,
        }
    }

    fn parse_compound(num: &str, den: &str) -> Option<Self> {
        match (num, den) {
            ("B", "s") => Some(Self::BytePerSec),
            ("KB", "s") => Some(Self::KBPerSec),
            ("MB", "s") => Some(Self::MBPerSec),
            ("GB", "s") => Some(Self::GBPerSec),
            ("m", "s") => Some(Self::MeterPerSec),
            ("km", "h") => Some(Self::KmPerHour),
            _ => None,
        }
    }

    const fn symbol(self) -> &'static str {
        match self {
            Self::Bit => "b",
            Self::Byte => "B",
            Self::KB => "KB",
            Self::MB => "MB",
            Self::GB => "GB",
            Self::TB => "TB",
            Self::KiB => "KiB",
            Self::MiB => "MiB",
            Self::GiB => "GiB",
            Self::TiB => "TiB",
            Self::Bps => "bps",
            Self::Kbps => "Kbps",
            Self::Mbps => "Mbps",
            Self::Gbps => "Gbps",
            Self::BytePerSec => "B/s",
            Self::KBPerSec => "KB/s",
            Self::MBPerSec => "MB/s",
            Self::GBPerSec => "GB/s",
            Self::MeterPerSec => "m/s",
            Self::KmPerHour => "km/h",
            Self::Mph => "mph",
            Self::Ns => "ns",
            Self::Us => "us",
            Self::Ms => "ms",
            Self::Sec => "s",
            Self::Min => "min",
            Self::Hour => "h",
            Self::Day => "day",
            Self::Nm => "nm",
            Self::Um => "um",
            Self::Mm => "mm",
            Self::Cm => "cm",
            Self::Meter => "m",
            Self::Km => "km",
            Self::Inch => "in",
            Self::Foot => "ft",
            Self::Yard => "yd",
            Self::Mile => "mi",
            Self::Mg => "mg",
            Self::Gram => "g",
            Self::Kg => "kg",
            Self::Tonne => "t",
            Self::Oz => "oz",
            Self::Lb => "lb",
            Self::Celsius => "C",
            Self::Fahrenheit => "F",
            Self::Kelvin => "K",
            Self::Joule => "J",
            Self::KiloJoule => "kJ",
            Self::WattHour => "Wh",
            Self::KiloWattHour => "kWh",
            Self::Watt => "W",
            Self::KiloWatt => "kW",
            Self::Deg => "deg",
            Self::Rad => "rad",
        }
    }

    const fn dimension(self) -> Dimension {
        match self {
            Self::Bit
            | Self::Byte
            | Self::KB
            | Self::MB
            | Self::GB
            | Self::TB
            | Self::KiB
            | Self::MiB
            | Self::GiB
            | Self::TiB => Dimension::Data,
            Self::Bps
            | Self::Kbps
            | Self::Mbps
            | Self::Gbps
            | Self::BytePerSec
            | Self::KBPerSec
            | Self::MBPerSec
            | Self::GBPerSec => Dimension::DataRate,
            Self::MeterPerSec | Self::KmPerHour | Self::Mph => Dimension::Speed,
            Self::Ns | Self::Us | Self::Ms | Self::Sec | Self::Min | Self::Hour | Self::Day => {
                Dimension::Time
            }
            Self::Nm
            | Self::Um
            | Self::Mm
            | Self::Cm
            | Self::Meter
            | Self::Km
            | Self::Inch
            | Self::Foot
            | Self::Yard
            | Self::Mile => Dimension::Length,
            Self::Mg | Self::Gram | Self::Kg | Self::Tonne | Self::Oz | Self::Lb => Dimension::Mass,
            Self::Celsius | Self::Fahrenheit | Self::Kelvin => Dimension::Temperature,
            Self::Joule | Self::KiloJoule | Self::WattHour | Self::KiloWattHour => {
                Dimension::Energy
            }
            Self::Watt | Self::KiloWatt => Dimension::Power,
            Self::Deg | Self::Rad => Dimension::Angle,
        }
    }

    fn linear_factor(self) -> f64 {
        match self {
            Self::Bit => 0.125,
            Self::Byte => 1.0,
            Self::KB => 1_000.0,
            Self::MB => 1_000_000.0,
            Self::GB => 1_000_000_000.0,
            Self::TB => 1_000_000_000_000.0,
            Self::KiB => 1_024.0,
            Self::MiB => 1_048_576.0,
            Self::GiB => 1_073_741_824.0,
            Self::TiB => 1_099_511_627_776.0,
            Self::Bps => 0.125,
            Self::Kbps => 125.0,
            Self::Mbps => 125_000.0,
            Self::Gbps => 125_000_000.0,
            Self::BytePerSec => 1.0,
            Self::KBPerSec => 1_000.0,
            Self::MBPerSec => 1_000_000.0,
            Self::GBPerSec => 1_000_000_000.0,
            Self::MeterPerSec => 1.0,
            Self::KmPerHour => 1_000.0 / 3_600.0,
            Self::Mph => 1_609.344 / 3_600.0,
            Self::Ns => 1e-9,
            Self::Us => 1e-6,
            Self::Ms => 1e-3,
            Self::Sec => 1.0,
            Self::Min => 60.0,
            Self::Hour => 3_600.0,
            Self::Day => 86_400.0,
            Self::Nm => 1e-9,
            Self::Um => 1e-6,
            Self::Mm => 1e-3,
            Self::Cm => 1e-2,
            Self::Meter => 1.0,
            Self::Km => 1_000.0,
            Self::Inch => 0.0254,
            Self::Foot => 0.3048,
            Self::Yard => 0.9144,
            Self::Mile => 1_609.344,
            Self::Mg => 1e-6,
            Self::Gram => 1e-3,
            Self::Kg => 1.0,
            Self::Tonne => 1_000.0,
            Self::Oz => 0.028_349_523_125,
            Self::Lb => 0.453_592_37,
            Self::Celsius | Self::Fahrenheit | Self::Kelvin => 1.0,
            Self::Joule => 1.0,
            Self::KiloJoule => 1_000.0,
            Self::WattHour => 3_600.0,
            Self::KiloWattHour => 3_600_000.0,
            Self::Watt => 1.0,
            Self::KiloWatt => 1_000.0,
            Self::Deg => std::f64::consts::PI / 180.0,
            Self::Rad => 1.0,
        }
    }

    fn convert(val: f64, from: Self, to: Self) -> Result<f64, String> {
        if from == to {
            return Ok(val);
        }
        if from.dimension() != to.dimension() {
            return Err(format!(
                "incompatible unit conversion: cannot convert '{}' ({}) to '{}' ({})",
                from.symbol(),
                from.dimension().label(),
                to.symbol(),
                to.dimension().label()
            ));
        }
        if from.dimension() == Dimension::Temperature {
            let kelvin = match from {
                Self::Celsius => val + 273.15,
                Self::Fahrenheit => (val - 32.0) * 5.0 / 9.0 + 273.15,
                Self::Kelvin => val,
                _ => unreachable!(),
            };
            let out = match to {
                Self::Celsius => kelvin - 273.15,
                Self::Fahrenheit => (kelvin - 273.15) * 9.0 / 5.0 + 32.0,
                Self::Kelvin => kelvin,
                _ => unreachable!(),
            };
            return Ok(out);
        }
        Ok(val * (from.linear_factor() / to.linear_factor()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BaseFmt {
    Dec,
    Hex,
    Bin,
    Oct,
}

impl BaseFmt {
    fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "dec" => Some(Self::Dec),
            "hex" => Some(Self::Hex),
            "bin" => Some(Self::Bin),
            "oct" => Some(Self::Oct),
            _ => None,
        }
    }
}

// =========================================================================
// Tokenizer
// =========================================================================

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Number { val: f64, exact_i64: Option<i64> },
    Ident(String),
    Str(String),
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Caret,
    Bang,
    Tilde,
    Amp,
    Pipe,
    Shl,
    Shr,
    Eq,
    LParen,
    RParen,
    Comma,
    Semi,
}

fn tokenize(input: &str) -> Result<Vec<Token>, String> {
    let chars: Vec<char> = input.chars().collect();
    let n = chars.len();
    let mut i = 0usize;
    let mut out = Vec::new();

    while i < n {
        let ch = chars[i];
        if ch == '\n' {
            out.push(Token::Semi);
            i += 1;
            continue;
        }
        if ch.is_whitespace() {
            i += 1;
            continue;
        }
        if ch == '#' || (ch == '/' && i + 1 < n && chars[i + 1] == '/') {
            while i < n && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }

        // Quoted string literal for `diff("x^2", 3)` / `integrate("x^2", 0, 3)`
        if ch == '"' || ch == '\'' {
            let quote = ch;
            i += 1;
            let mut buf = String::new();
            let mut closed = false;
            while i < n {
                let c = chars[i];
                if c == '\\' && i + 1 < n {
                    i += 1;
                    buf.push(chars[i]);
                    i += 1;
                    continue;
                }
                if c == quote {
                    closed = true;
                    i += 1;
                    break;
                }
                buf.push(c);
                i += 1;
            }
            if !closed {
                return Err("unterminated string literal".to_string());
            }
            out.push(Token::Str(buf));
            continue;
        }

        // Numeric literal (decimal, scientific, 0x/0b/0o)
        if ch.is_ascii_digit() || (ch == '.' && i + 1 < n && chars[i + 1].is_ascii_digit()) {
            if ch == '0' && i + 1 < n && matches!(chars[i + 1], 'x' | 'X' | 'b' | 'B' | 'o' | 'O')
            {
                let radix_ch = chars[i + 1].to_ascii_lowercase();
                let radix = match radix_ch {
                    'x' => 16u32,
                    'b' => 2u32,
                    'o' => 8u32,
                    _ => unreachable!(),
                };
                i += 2;
                let mut digits = String::new();
                while i < n && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                    if chars[i] != '_' {
                        digits.push(chars[i]);
                    }
                    i += 1;
                }
                if digits.is_empty() {
                    return Err(format!("expected digits after 0{radix_ch} prefix"));
                }
                let parsed = u64::from_str_radix(&digits, radix)
                    .map_err(|_| format!("invalid base-{radix} integer literal '0{radix_ch}{digits}'"))?;
                let exact = i64::try_from(parsed).ok();
                out.push(Token::Number {
                    val: parsed as f64,
                    exact_i64: exact,
                });
                continue;
            }

            let mut buf = String::new();
            let mut saw_dot = false;
            let mut saw_exp = false;
            while i < n {
                let c = chars[i];
                if c.is_ascii_digit() {
                    buf.push(c);
                    i += 1;
                } else if c == '_' {
                    i += 1;
                } else if c == '.' && !saw_dot && !saw_exp {
                    saw_dot = true;
                    buf.push(c);
                    i += 1;
                } else if (c == 'e' || c == 'E') && !saw_exp {
                    // Only treat `e`/`E` as scientific exponent when followed by digits or [+-]digits!
                    // Otherwise `2e` parses cleanly as `2 * e` (Euler's constant).
                    let exp_ok = if i + 1 < n && chars[i + 1].is_ascii_digit() {
                        true
                    } else {
                        i + 2 < n
                            && (chars[i + 1] == '+' || chars[i + 1] == '-')
                            && chars[i + 2].is_ascii_digit()
                    };
                    if exp_ok {
                        saw_exp = true;
                        buf.push('e');
                        i += 1;
                        if i < n && (chars[i] == '+' || chars[i] == '-') {
                            buf.push(chars[i]);
                            i += 1;
                        }
                    } else {
                        break;
                    }
                } else {
                    break;
                }
            }
            let val = buf
                .parse::<f64>()
                .map_err(|_| format!("invalid numeric literal '{buf}'"))?;
            if !val.is_finite() {
                return Err(format!("numeric literal overflows finite f64: '{buf}'"));
            }
            let exact_i64 = if !saw_dot && !saw_exp {
                buf.parse::<i64>().ok()
            } else {
                None
            };
            out.push(Token::Number { val, exact_i64 });
            continue;
        }

        // Identifiers (ASCII alpha, `_`, or micro sign `µ`/`μ` for `µs`/`µm`)
        if ch.is_ascii_alphabetic() || ch == '_' || ch == '\u{00b5}' || ch == '\u{03bc}' {
            let mut ident = String::new();
            while i < n
                && (chars[i].is_ascii_alphanumeric()
                    || chars[i] == '_'
                    || chars[i] == '\u{00b5}'
                    || chars[i] == '\u{03bc}')
            {
                ident.push(chars[i]);
                i += 1;
            }
            out.push(Token::Ident(ident));
            continue;
        }

        match ch {
            '+' => {
                out.push(Token::Plus);
                i += 1;
            }
            '-' => {
                out.push(Token::Minus);
                i += 1;
            }
            '*' => {
                if i + 1 < n && chars[i + 1] == '*' {
                    out.push(Token::Caret);
                    i += 2;
                } else {
                    out.push(Token::Star);
                    i += 1;
                }
            }
            '/' => {
                out.push(Token::Slash);
                i += 1;
            }
            '%' => {
                out.push(Token::Percent);
                i += 1;
            }
            '^' => {
                out.push(Token::Caret);
                i += 1;
            }
            '!' => {
                out.push(Token::Bang);
                i += 1;
            }
            '~' => {
                out.push(Token::Tilde);
                i += 1;
            }
            '&' => {
                out.push(Token::Amp);
                i += 1;
            }
            '|' => {
                out.push(Token::Pipe);
                i += 1;
            }
            '<' if i + 1 < n && chars[i + 1] == '<' => {
                out.push(Token::Shl);
                i += 2;
            }
            '>' if i + 1 < n && chars[i + 1] == '>' => {
                out.push(Token::Shr);
                i += 2;
            }
            '=' => {
                out.push(Token::Eq);
                i += 1;
            }
            '(' => {
                out.push(Token::LParen);
                i += 1;
            }
            ')' => {
                out.push(Token::RParen);
                i += 1;
            }
            ',' => {
                out.push(Token::Comma);
                i += 1;
            }
            ';' => {
                out.push(Token::Semi);
                i += 1;
            }
            other => {
                return Err(format!("unexpected character '{other}' at position {i}"));
            }
        }
    }

    Ok(out)
}

// =========================================================================
// Evaluator Environment & Recursive-Descent Parser
// =========================================================================

#[derive(Debug, Clone)]
struct EvalValue {
    num: f64,
    exact_i64: Option<i64>,
    unit: Option<Unit>,
    base_fmt: Option<BaseFmt>,
}

impl EvalValue {
    fn scalar(num: f64) -> Self {
        Self {
            num,
            exact_i64: None,
            unit: None,
            base_fmt: None,
        }
    }

    fn int(v: i64) -> Self {
        Self {
            num: v as f64,
            exact_i64: Some(v),
            unit: None,
            base_fmt: None,
        }
    }

    fn with_unit(num: f64, unit: Unit) -> Self {
        Self {
            num,
            exact_i64: finite_exact_i64(num),
            unit: Some(unit),
            base_fmt: None,
        }
    }

    fn as_i64_exact(&self, op: &str) -> Result<i64, String> {
        if self.unit.is_some() {
            return Err(format!("bitwise/integer operation '{op}' cannot operate on values with physical units"));
        }
        if let Some(i) = self.exact_i64 {
            return Ok(i);
        }
        finite_exact_i64(self.num).ok_or_else(|| {
            format!(
                "operation '{op}' requires an exact integer within i64 range, got {}",
                self.num
            )
        })
    }
}

#[derive(Debug, Clone)]
enum ArgVal {
    Num(EvalValue),
    Str(String),
}

struct EvalEnv {
    vars: BTreeMap<String, f64>,
    var_exact: BTreeMap<String, i64>,
    var_units: BTreeMap<String, Unit>,
    steps: Vec<CalcStep>,
    precision: usize,
}

struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
    env: &'a mut EvalEnv,
    depth: usize,
}

impl<'a> Parser<'a> {
    fn new(tokens: &'a [Token], env: &'a mut EvalEnv, depth: usize) -> Self {
        Self {
            tokens,
            pos: 0,
            env,
            depth,
        }
    }

    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn peek_offset(&self, off: usize) -> Option<&Token> {
        self.tokens.get(self.pos + off)
    }

    fn next(&mut self) -> Option<Token> {
        let tok = self.tokens.get(self.pos)?.clone();
        self.pos += 1;
        Some(tok)
    }

    fn enter_depth(&mut self) -> Result<(), String> {
        self.depth += 1;
        if self.depth > MAX_RECURSION_DEPTH {
            return Err(format!(
                "maximum expression nesting depth exceeded ({MAX_RECURSION_DEPTH})"
            ));
        }
        Ok(())
    }

    fn leave_depth(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    fn parse_program(&mut self) -> Result<EvalValue, String> {
        let mut last: Option<EvalValue> = None;
        let mut stmt_count = 0usize;

        while self.pos < self.tokens.len() {
            while matches!(self.peek(), Some(Token::Semi)) {
                self.pos += 1;
            }
            if self.pos >= self.tokens.len() {
                break;
            }
            stmt_count += 1;
            if stmt_count > MAX_STATEMENTS {
                return Err(format!(
                    "maximum statement count exceeded ({MAX_STATEMENTS})"
                ));
            }
            let val = self.parse_statement()?;
            last = Some(val);
            match self.peek() {
                Some(Token::Semi) => {
                    self.pos += 1;
                }
                None => break,
                Some(tok) => {
                    return Err(format!("unexpected token {tok:?} after expression"));
                }
            }
        }

        last.ok_or_else(|| "expression contains no evaluable statements".to_string())
    }

    fn parse_statement(&mut self) -> Result<EvalValue, String> {
        // `let x = expr`
        if matches!(self.peek(), Some(Token::Ident(s)) if s == "let") {
            self.pos += 1;
            let name = match self.next() {
                Some(Token::Ident(id)) => id,
                _ => return Err("expected variable name after 'let'".to_string()),
            };
            if !matches!(self.next(), Some(Token::Eq)) {
                return Err(format!("expected '=' after 'let {name}'"));
            }
            let val = self.parse_conversion()?;
            self.bind_var(&name, &val, true)?;
            return Ok(val);
        }

        // `x = expr`
        if let (Some(Token::Ident(name)), Some(Token::Eq)) = (self.peek().cloned(), self.peek_offset(1))
        {
            self.pos += 2;
            let val = self.parse_conversion()?;
            self.bind_var(&name, &val, false)?;
            return Ok(val);
        }

        self.parse_conversion()
    }

    fn bind_var(&mut self, name: &str, val: &EvalValue, with_let: bool) -> Result<(), String> {
        if !val.num.is_finite() {
            return Err(format!("cannot bind non-finite value to '{name}'"));
        }
        if matches!(name, "let" | "in" | "to" | "xor") {
            return Err(format!("cannot bind reserved keyword '{name}'"));
        }
        self.env.vars.insert(name.to_string(), val.num);
        if let Some(ex) = val.exact_i64 {
            self.env.var_exact.insert(name.to_string(), ex);
        } else {
            self.env.var_exact.remove(name);
        }
        if let Some(u) = val.unit {
            self.env.var_units.insert(name.to_string(), u);
        } else {
            self.env.var_units.remove(name);
        }
        let label = if with_let {
            format!("let {name}")
        } else {
            name.to_string()
        };
        let exact = val.exact_i64.or_else(|| finite_exact_i64(val.num));
        let formatted = format_value(val.num, exact, val.unit, val.base_fmt, self.env.precision);
        self.env.steps.push(CalcStep {
            label,
            value: formatted,
        });
        Ok(())
    }

    fn parse_conversion(&mut self) -> Result<EvalValue, String> {
        let mut val = self.parse_bitor()?;
        while matches!(self.peek(), Some(Token::Ident(kw)) if kw == "in" || kw == "to") {
            self.pos += 1;
            let target_ident = match self.next() {
                Some(Token::Ident(id)) => id,
                _ => return Err("expected unit or base name after 'in'/'to'".to_string()),
            };

            // Check compound target unit first: e.g. `MB/s`, `km/h`, `m/s`
            if let (Some(Token::Slash), Some(Token::Ident(den))) =
                (self.peek_offset(0), self.peek_offset(1).cloned())
            {
                if let Some(comp) = Unit::parse_compound(&target_ident, &den) {
                    self.pos += 2;
                    val = self.apply_unit_conversion(val, comp)?;
                    continue;
                }
            }

            if let Some(base) = BaseFmt::parse(&target_ident) {
                let exact = val.as_i64_exact(&format!("to {target_ident}"))?;
                let out = EvalValue {
                    num: exact as f64,
                    exact_i64: Some(exact),
                    unit: None,
                    base_fmt: Some(base),
                };
                let formatted = format_value(out.num, Some(exact), None, Some(base), self.env.precision);
                self.env.steps.push(CalcStep {
                    label: format!("to {target_ident}"),
                    value: formatted,
                });
                val = out;
                continue;
            }

            let target_unit = Unit::parse_single(&target_ident)
                .ok_or_else(|| format!("unknown conversion target '{target_ident}'"))?;
            val = self.apply_unit_conversion(val, target_unit)?;
        }
        Ok(val)
    }

    fn apply_unit_conversion(&mut self, val: EvalValue, target: Unit) -> Result<EvalValue, String> {
        let src = val.unit.ok_or_else(|| {
            format!(
                "cannot convert dimensionless value to unit '{}' (attach a source unit first)",
                target.symbol()
            )
        })?;
        let converted = Unit::convert(val.num, src, target)?;
        if !converted.is_finite() {
            return Err("unit conversion overflowed finite f64".to_string());
        }
        let exact = finite_exact_i64(converted);
        let out = EvalValue {
            num: converted,
            exact_i64: exact,
            unit: Some(target),
            base_fmt: None,
        };
        self.env.steps.push(CalcStep {
            label: format!("{} -> {}", src.symbol(), target.symbol()),
            value: format_value(converted, exact, Some(target), None, self.env.precision),
        });
        Ok(out)
    }

    fn parse_bitor(&mut self) -> Result<EvalValue, String> {
        let mut lhs = self.parse_bitxor()?;
        while matches!(self.peek(), Some(Token::Pipe)) {
            self.pos += 1;
            let rhs = self.parse_bitxor()?;
            let a = lhs.as_i64_exact("|")?;
            let b = rhs.as_i64_exact("|")?;
            lhs = EvalValue::int(a | b);
        }
        Ok(lhs)
    }

    fn parse_bitxor(&mut self) -> Result<EvalValue, String> {
        let mut lhs = self.parse_bitand()?;
        while matches!(self.peek(), Some(Token::Ident(kw)) if kw.eq_ignore_ascii_case("xor")) {
            self.pos += 1;
            let rhs = self.parse_bitand()?;
            let a = lhs.as_i64_exact("xor")?;
            let b = rhs.as_i64_exact("xor")?;
            lhs = EvalValue::int(a ^ b);
        }
        Ok(lhs)
    }

    fn parse_bitand(&mut self) -> Result<EvalValue, String> {
        let mut lhs = self.parse_shift()?;
        while matches!(self.peek(), Some(Token::Amp)) {
            self.pos += 1;
            let rhs = self.parse_shift()?;
            let a = lhs.as_i64_exact("&")?;
            let b = rhs.as_i64_exact("&")?;
            lhs = EvalValue::int(a & b);
        }
        Ok(lhs)
    }

    fn parse_shift(&mut self) -> Result<EvalValue, String> {
        let mut lhs = self.parse_add()?;
        loop {
            match self.peek() {
                Some(Token::Shl) => {
                    self.pos += 1;
                    let rhs = self.parse_add()?;
                    let a = lhs.as_i64_exact("<<")?;
                    let s = rhs.as_i64_exact("<<")?;
                    if !(0..64).contains(&s) {
                        return Err(format!("shift count {s} out of range 0..64 for '<<'"));
                    }
                    lhs = EvalValue::int(a.wrapping_shl(s as u32));
                }
                Some(Token::Shr) => {
                    self.pos += 1;
                    let rhs = self.parse_add()?;
                    let a = lhs.as_i64_exact(">>")?;
                    let s = rhs.as_i64_exact(">>")?;
                    if !(0..64).contains(&s) {
                        return Err(format!("shift count {s} out of range 0..64 for '>>'"));
                    }
                    lhs = EvalValue::int(a.wrapping_shr(s as u32));
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_add(&mut self) -> Result<EvalValue, String> {
        let mut lhs = self.parse_mul()?;
        loop {
            match self.peek() {
                Some(Token::Plus) => {
                    self.pos += 1;
                    let rhs = self.parse_mul()?;
                    lhs = combine_additive(lhs, rhs, true)?;
                }
                Some(Token::Minus) => {
                    self.pos += 1;
                    let rhs = self.parse_mul()?;
                    lhs = combine_additive(lhs, rhs, false)?;
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn can_start_implicit_mul(&self) -> bool {
        match self.peek() {
            Some(Token::LParen) => true,
            Some(Token::Ident(id)) => {
                if matches!(id.as_str(), "in" | "to" | "let") || id.eq_ignore_ascii_case("xor") {
                    return false;
                }
                // If it's a known function call like `2sin(0)`, allow implicit mul.
                if matches!(self.peek_offset(1), Some(Token::LParen)) {
                    return true;
                }
                // If it's a bound variable or built-in constant (not a standalone unit suffix already consumed), allow implicit mul!
                self.env.vars.contains_key(id) || resolve_constant(id).is_some()
            }
            _ => false,
        }
    }

    fn parse_mul(&mut self) -> Result<EvalValue, String> {
        let mut lhs = self.parse_unary()?;
        loop {
            match self.peek() {
                Some(Token::Star) => {
                    self.pos += 1;
                    let rhs = self.parse_unary()?;
                    lhs = combine_mul(lhs, rhs)?;
                }
                Some(Token::Slash) => {
                    self.pos += 1;
                    let rhs = self.parse_unary()?;
                    lhs = combine_div(lhs, rhs)?;
                }
                Some(Token::Percent) => {
                    self.pos += 1;
                    let rhs = self.parse_unary()?;
                    if rhs.num == 0.0 {
                        return Err("modulo by zero".to_string());
                    }
                    if lhs.unit.is_some() || rhs.unit.is_some() {
                        return Err("modulo '%' requires dimensionless operands".to_string());
                    }
                    let exact = match (lhs.exact_i64, rhs.exact_i64) {
                        (Some(a), Some(b)) => a.checked_rem(b),
                        _ => None,
                    };
                    lhs = EvalValue {
                        num: lhs.num % rhs.num,
                        exact_i64: exact,
                        unit: None,
                        base_fmt: None,
                    };
                }
                _ if self.can_start_implicit_mul() => {
                    let rhs = self.parse_power()?;
                    lhs = combine_mul(lhs, rhs)?;
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<EvalValue, String> {
        self.enter_depth()?;
        let res = match self.peek() {
            Some(Token::Plus) => {
                self.pos += 1;
                self.parse_unary()
            }
            Some(Token::Minus) => {
                self.pos += 1;
                let v = self.parse_unary()?;
                Ok(EvalValue {
                    num: -v.num,
                    exact_i64: v.exact_i64.and_then(i64::checked_neg),
                    unit: v.unit,
                    base_fmt: v.base_fmt,
                })
            }
            Some(Token::Tilde) => {
                self.pos += 1;
                let v = self.parse_unary()?;
                let i = v.as_i64_exact("~")?;
                Ok(EvalValue::int(!i))
            }
            _ => self.parse_power(),
        };
        self.leave_depth();
        res
    }

    fn parse_power(&mut self) -> Result<EvalValue, String> {
        let base = self.parse_postfix()?;
        if matches!(self.peek(), Some(Token::Caret)) {
            self.pos += 1;
            self.enter_depth()?;
            let exp_res = self.parse_unary();
            self.leave_depth();
            let exp = exp_res?;
            if base.unit.is_some() || exp.unit.is_some() {
                return Err("exponentiation '^' requires dimensionless operands".to_string());
            }
            let val = base.num.powf(exp.num);
            if !val.is_finite() {
                return Err(format!("power overflow or invalid domain: {}^{}", base.num, exp.num));
            }
            let exact = match (base.exact_i64, exp.exact_i64) {
                (Some(b), Some(e)) if e >= 0 && e <= i64::from(u32::MAX) => b.checked_pow(e as u32),
                _ => None,
            };
            return Ok(EvalValue {
                num: val,
                exact_i64: exact,
                unit: None,
                base_fmt: None,
            });
        }
        Ok(base)
    }

    fn parse_postfix(&mut self) -> Result<EvalValue, String> {
        let mut val = self.parse_primary()?;

        // Postfix factorial `!`
        while matches!(self.peek(), Some(Token::Bang)) {
            self.pos += 1;
            if val.unit.is_some() {
                return Err("factorial '!' requires a dimensionless integer".to_string());
            }
            let f = eval_factorial(val.num)?;
            val = EvalValue {
                num: f,
                exact_i64: finite_exact_i64(f),
                unit: None,
                base_fmt: None,
            };
        }

        // Optional postfix physical/systems unit suffix (e.g. `16 GiB`, `100 C`, `10 MB/s`, `12 in to cm`)
        if val.unit.is_none() {
            val.unit = self.try_consume_postfix_unit();
        }

        Ok(val)
    }

    fn try_consume_postfix_unit(&mut self) -> Option<Unit> {
        let ident = match self.peek() {
            Some(Token::Ident(s)) => s.clone(),
            _ => return None,
        };

        // Never swallow a function call like `2sin(0)` or `2min(3, 4)` as a unit!
        if matches!(self.peek_offset(1), Some(Token::LParen)) {
            return None;
        }
        // Never swallow a bound variable as a unit!
        if self.env.vars.contains_key(&ident) {
            return None;
        }
        // Check compound unit `<ident>/<ident>` first (e.g., `MB/s`, `km/h`, `m/s`)!
        if let (Some(Token::Slash), Some(Token::Ident(den))) =
            (self.peek_offset(1), self.peek_offset(2))
        {
            if let Some(comp) = Unit::parse_compound(&ident, den) {
                self.pos += 3;
                return Some(comp);
            }
        }

        // Disambiguate `in` (inch unit vs conversion operator):
        // Treat `in` as postfix `Inch` ONLY when followed by another `in`/`to`, operator, `)`, `;`, `,`, or EOF.
        if ident == "in" {
            let is_inch = matches!(
                self.peek_offset(1),
                None
                    | Some(
                        Token::Plus
                            | Token::Minus
                            | Token::Star
                            | Token::Slash
                            | Token::RParen
                            | Token::Comma
                            | Token::Semi
                    )
            ) || matches!(self.peek_offset(1), Some(Token::Ident(nx)) if nx == "in" || nx == "to");
            if is_inch {
                self.pos += 1;
                return Some(Unit::Inch);
            }
            return None;
        }

        // Never treat reserved keywords or non-unit constants like `pi`, `e`, `tau`, `phi`, `c`, `G`, `kB`, `NA` as units.
        if matches!(ident.as_str(), "to" | "let" | "xor" | "XOR") {
            return None;
        }

        if let Some(u) = Unit::parse_single(&ident) {
            self.pos += 1;
            return Some(u);
        }
        None
    }

    fn parse_primary(&mut self) -> Result<EvalValue, String> {
        self.enter_depth()?;
        let res = match self.next() {
            Some(Token::Number { val, exact_i64 }) => Ok(EvalValue {
                num: val,
                exact_i64,
                unit: None,
                base_fmt: None,
            }),
            Some(Token::LParen) => {
                let inner = self.parse_conversion()?;
                if !matches!(self.next(), Some(Token::RParen)) {
                    return Err("missing closing parenthesis ')'".to_string());
                }
                Ok(inner)
            }
            Some(Token::Ident(name)) => {
                if matches!(self.peek(), Some(Token::LParen)) {
                    self.pos += 1; // consume '('
                    let mut args = Vec::new();
                    if !matches!(self.peek(), Some(Token::RParen)) {
                        loop {
                            if let Some(Token::Str(s)) = self.peek().cloned() {
                                self.pos += 1;
                                args.push(ArgVal::Str(s));
                            } else {
                                let arg_v = self.parse_conversion()?;
                                args.push(ArgVal::Num(arg_v));
                            }
                            match self.peek() {
                                Some(Token::Comma) => {
                                    self.pos += 1;
                                }
                                Some(Token::RParen) => break,
                                other => {
                                    return Err(format!(
                                        "expected ',' or ')' in call to '{name}', found {other:?}"
                                    ));
                                }
                            }
                        }
                    }
                    if !matches!(self.next(), Some(Token::RParen)) {
                        return Err(format!("missing ')' after arguments to '{name}'"));
                    }
                    self.eval_function(&name, &args)
                } else if let Some(&v) = self.env.vars.get(&name) {
                    Ok(EvalValue {
                        num: v,
                        exact_i64: self.env.var_exact.get(&name).copied(),
                        unit: self.env.var_units.get(&name).copied(),
                        base_fmt: None,
                    })
                } else if let Some(c) = resolve_constant(&name) {
                    Ok(EvalValue::scalar(c))
                } else {
                    Err(format!("unknown identifier '{name}'"))
                }
            }
            Some(Token::Str(_)) => {
                Err("string literal is only valid as an argument to diff()/deriv()/integrate()".to_string())
            }
            Some(other) => Err(format!("unexpected token {other:?} in expression")),
            None => Err("unexpected end of expression".to_string()),
        };
        self.leave_depth();
        res
    }

    fn eval_function(&mut self, name: &str, args: &[ArgVal]) -> Result<EvalValue, String> {
        let lower = name.to_ascii_lowercase();
        let num_arg = |idx: usize| -> Result<&EvalValue, String> {
            match args.get(idx) {
                Some(ArgVal::Num(v)) => Ok(v),
                Some(ArgVal::Str(_)) => {
                    Err(format!("function '{name}' argument {} expects a number", idx + 1))
                }
                None => Err(format!("function '{name}' missing argument {}", idx + 1)),
            }
        };
        let angle_rad = |v: &EvalValue| -> Result<f64, String> {
            match v.unit {
                None | Some(Unit::Rad) => Ok(v.num),
                Some(Unit::Deg) => Ok(v.num.to_radians()),
                Some(u) => Err(format!(
                    "trigonometric function '{name}' does not accept unit '{}'",
                    u.symbol()
                )),
            }
        };
        let require_arity = |expected: usize| -> Result<(), String> {
            if args.len() != expected {
                return Err(format!(
                    "function '{name}' expects {expected} argument(s), got {}",
                    args.len()
                ));
            }
            Ok(())
        };
        let collect_nums = || -> Result<Vec<f64>, String> {
            if args.is_empty() {
                return Err(format!("function '{name}' requires at least 1 numeric argument"));
            }
            let mut vals = Vec::with_capacity(args.len());
            for (idx, a) in args.iter().enumerate() {
                match a {
                    ArgVal::Num(v) => vals.push(v.num),
                    ArgVal::Str(_) => {
                        return Err(format!(
                            "function '{name}' argument {} must be numeric",
                            idx + 1
                        ));
                    }
                }
            }
            Ok(vals)
        };

        let out: EvalValue = match lower.as_str() {
            // Trigonometry
            "sin" => {
                require_arity(1)?;
                EvalValue::scalar(angle_rad(num_arg(0)?)?.sin())
            }
            "cos" => {
                require_arity(1)?;
                EvalValue::scalar(angle_rad(num_arg(0)?)?.cos())
            }
            "tan" => {
                require_arity(1)?;
                EvalValue::scalar(angle_rad(num_arg(0)?)?.tan())
            }
            "asin" => {
                require_arity(1)?;
                let x = num_arg(0)?.num;
                if !(-1.0..=1.0).contains(&x) {
                    return Err(format!("asin({x}) out of domain [-1, 1]"));
                }
                EvalValue::scalar(x.asin())
            }
            "acos" => {
                require_arity(1)?;
                let x = num_arg(0)?.num;
                if !(-1.0..=1.0).contains(&x) {
                    return Err(format!("acos({x}) out of domain [-1, 1]"));
                }
                EvalValue::scalar(x.acos())
            }
            "atan" => {
                require_arity(1)?;
                EvalValue::scalar(num_arg(0)?.num.atan())
            }
            "atan2" => {
                require_arity(2)?;
                EvalValue::scalar(num_arg(0)?.num.atan2(num_arg(1)?.num))
            }
            // Hyperbolic
            "sinh" => {
                require_arity(1)?;
                EvalValue::scalar(num_arg(0)?.num.sinh())
            }
            "cosh" => {
                require_arity(1)?;
                EvalValue::scalar(num_arg(0)?.num.cosh())
            }
            "tanh" => {
                require_arity(1)?;
                EvalValue::scalar(num_arg(0)?.num.tanh())
            }
            // Logarithms & exponentials
            "ln" => {
                require_arity(1)?;
                let x = num_arg(0)?.num;
                if x <= 0.0 {
                    return Err(format!("ln({x}) requires x > 0"));
                }
                EvalValue::scalar(x.ln())
            }
            "log" => match args.len() {
                1 => {
                    let x = num_arg(0)?.num;
                    if x <= 0.0 {
                        return Err(format!("log({x}) requires x > 0"));
                    }
                    EvalValue::scalar(x.ln())
                }
                2 => {
                    let x = num_arg(0)?.num;
                    let base = num_arg(1)?.num;
                    if x <= 0.0 || base <= 0.0 || (base - 1.0).abs() < f64::EPSILON {
                        return Err(format!("log({x}, {base}) requires x > 0, base > 0, base != 1"));
                    }
                    EvalValue::scalar(x.log(base))
                }
                got => return Err(format!("function 'log' expects 1 or 2 arguments, got {got}")),
            },
            "log2" => {
                require_arity(1)?;
                let x = num_arg(0)?.num;
                if x <= 0.0 {
                    return Err(format!("log2({x}) requires x > 0"));
                }
                EvalValue::scalar(x.log2())
            }
            "log10" => {
                require_arity(1)?;
                let x = num_arg(0)?.num;
                if x <= 0.0 {
                    return Err(format!("log10({x}) requires x > 0"));
                }
                EvalValue::scalar(x.log10())
            }
            "exp" => {
                require_arity(1)?;
                EvalValue::scalar(num_arg(0)?.num.exp())
            }
            // Roots & rounding
            "sqrt" => {
                require_arity(1)?;
                let x = num_arg(0)?.num;
                if x < 0.0 {
                    return Err(format!("sqrt({x}) requires x >= 0"));
                }
                EvalValue::scalar(x.sqrt())
            }
            "cbrt" => {
                require_arity(1)?;
                EvalValue::scalar(num_arg(0)?.num.cbrt())
            }
            "abs" => {
                require_arity(1)?;
                let v = num_arg(0)?;
                EvalValue {
                    num: v.num.abs(),
                    exact_i64: v.exact_i64.and_then(i64::checked_abs),
                    unit: v.unit,
                    base_fmt: None,
                }
            }
            "floor" => {
                require_arity(1)?;
                let v = num_arg(0)?;
                let f = v.num.floor();
                EvalValue {
                    num: f,
                    exact_i64: finite_exact_i64(f),
                    unit: v.unit,
                    base_fmt: None,
                }
            }
            "ceil" => {
                require_arity(1)?;
                let v = num_arg(0)?;
                let f = v.num.ceil();
                EvalValue {
                    num: f,
                    exact_i64: finite_exact_i64(f),
                    unit: v.unit,
                    base_fmt: None,
                }
            }
            "round" => {
                require_arity(1)?;
                let v = num_arg(0)?;
                let f = v.num.round();
                EvalValue {
                    num: f,
                    exact_i64: finite_exact_i64(f),
                    unit: v.unit,
                    base_fmt: None,
                }
            }
            "sign" => {
                require_arity(1)?;
                let x = num_arg(0)?.num;
                let s = if x > 0.0 {
                    1i64
                } else if x < 0.0 {
                    -1i64
                } else {
                    0i64
                };
                EvalValue::int(s)
            }
            // Integer & combinatorics
            "gcd" => {
                require_arity(2)?;
                let a = num_arg(0)?.as_i64_exact("gcd")?;
                let b = num_arg(1)?.as_i64_exact("gcd")?;
                let g = gcd_u64(a.unsigned_abs(), b.unsigned_abs());
                EvalValue {
                    num: g as f64,
                    exact_i64: i64::try_from(g).ok(),
                    unit: None,
                    base_fmt: None,
                }
            }
            "lcm" => {
                require_arity(2)?;
                let a = num_arg(0)?.as_i64_exact("lcm")?.unsigned_abs();
                let b = num_arg(1)?.as_i64_exact("lcm")?.unsigned_abs();
                let res = if a == 0 || b == 0 {
                    0u64
                } else {
                    let g = gcd_u64(a, b);
                    (a / g)
                        .checked_mul(b)
                        .ok_or_else(|| format!("lcm({a}, {b}) overflows u64"))?
                };
                EvalValue {
                    num: res as f64,
                    exact_i64: i64::try_from(res).ok(),
                    unit: None,
                    base_fmt: None,
                }
            }
            "fact" => {
                require_arity(1)?;
                let f = eval_factorial(num_arg(0)?.num)?;
                EvalValue {
                    num: f,
                    exact_i64: finite_exact_i64(f),
                    unit: None,
                    base_fmt: None,
                }
            }
            "comb" => {
                require_arity(2)?;
                let n = num_arg(0)?.as_i64_exact("comb")?;
                let k = num_arg(1)?.as_i64_exact("comb")?;
                if n < 0 || k < 0 || k > n {
                    return Err(format!("comb({n}, {k}) requires 0 <= k <= n"));
                }
                let f = eval_comb(n as u64, k as u64)?;
                EvalValue {
                    num: f,
                    exact_i64: finite_exact_i64(f),
                    unit: None,
                    base_fmt: None,
                }
            }
            "perm" => {
                require_arity(2)?;
                let n = num_arg(0)?.as_i64_exact("perm")?;
                let k = num_arg(1)?.as_i64_exact("perm")?;
                if n < 0 || k < 0 || k > n {
                    return Err(format!("perm({n}, {k}) requires 0 <= k <= n"));
                }
                let f = eval_perm(n as u64, k as u64)?;
                EvalValue {
                    num: f,
                    exact_i64: finite_exact_i64(f),
                    unit: None,
                    base_fmt: None,
                }
            }
            // Statistics & interpolation
            "min" => {
                let vals = collect_nums()?;
                let m = vals
                    .into_iter()
                    .reduce(f64::min)
                    .ok_or_else(|| "min requires >= 1 argument".to_string())?;
                EvalValue::scalar(m)
            }
            "max" => {
                let vals = collect_nums()?;
                let m = vals
                    .into_iter()
                    .reduce(f64::max)
                    .ok_or_else(|| "max requires >= 1 argument".to_string())?;
                EvalValue::scalar(m)
            }
            "sum" => {
                let vals = collect_nums()?;
                EvalValue::scalar(vals.into_iter().sum())
            }
            "mean" => {
                let vals = collect_nums()?;
                let n = vals.len() as f64;
                EvalValue::scalar(vals.into_iter().sum::<f64>() / n)
            }
            "median" => {
                let mut vals = collect_nums()?;
                vals.sort_by(f64::total_cmp);
                let len = vals.len();
                let med = if len % 2 == 1 {
                    vals[len / 2]
                } else {
                    (vals[len / 2 - 1] + vals[len / 2]) * 0.5
                };
                EvalValue::scalar(med)
            }
            "var" => {
                let vals = collect_nums()?;
                let n = vals.len() as f64;
                let mean = vals.iter().sum::<f64>() / n;
                let v = vals.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n;
                EvalValue::scalar(v)
            }
            "std" => {
                let vals = collect_nums()?;
                let n = vals.len() as f64;
                let mean = vals.iter().sum::<f64>() / n;
                let v = vals.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n;
                EvalValue::scalar(v.sqrt())
            }
            "clamp" => {
                require_arity(3)?;
                let x = num_arg(0)?.num;
                let lo = num_arg(1)?.num;
                let hi = num_arg(2)?.num;
                if lo > hi {
                    return Err(format!("clamp requires min <= max, got {lo} > {hi}"));
                }
                EvalValue::scalar(x.clamp(lo, hi))
            }
            "lerp" => {
                require_arity(3)?;
                let a = num_arg(0)?.num;
                let b = num_arg(1)?.num;
                let t = num_arg(2)?.num;
                EvalValue::scalar(a + (b - a) * t)
            }
            // Information theory
            "shannon_entropy" => {
                let vals = collect_nums()?;
                if vals.iter().any(|&p| p < 0.0) {
                    return Err("shannon_entropy requires non-negative probabilities/weights".to_string());
                }
                let total: f64 = vals.iter().sum();
                if total <= 0.0 {
                    return Err("shannon_entropy requires positive probability sum".to_string());
                }
                let mut h = 0.0;
                for p in vals {
                    if p > 0.0 {
                        let q = p / total;
                        h -= q * q.log2();
                    }
                }
                EvalValue::scalar(h)
            }
            // LLM & Systems Engineering
            "vram" => {
                if !(2..=4).contains(&args.len()) {
                    return Err(format!(
                        "vram(params_b, quant_bits[, ctx_k[, overhead_pct]]) expects 2..=4 args, got {}",
                        args.len()
                    ));
                }
                let params_b = num_arg(0)?.num;
                let quant_bits = num_arg(1)?.num;
                let ctx_k = if args.len() >= 3 {
                    num_arg(2)?.num
                } else {
                    4.0
                };
                let overhead_pct = if args.len() >= 4 {
                    num_arg(3)?.num
                } else {
                    15.0
                };
                if params_b <= 0.0 || quant_bits <= 0.0 || quant_bits > 64.0 || ctx_k < 0.0 || overhead_pct < 0.0 {
                    return Err("vram requires params_b > 0, 0 < quant_bits <= 64, ctx_k >= 0, overhead_pct >= 0".to_string());
                }
                let weights_gib = (params_b * 1e9 * (quant_bits / 8.0)) / 1_073_741_824.0;
                // Practical GQA-aware FP16 KV cache estimate scaling cleanly with sqrt(params_b).
                let kv_bytes_per_token = 48_000.0 * params_b.sqrt();
                let kv_gib = (ctx_k * 1_024.0 * kv_bytes_per_token) / 1_073_741_824.0;
                let total_gib = (weights_gib + kv_gib) * (1.0 + overhead_pct / 100.0);
                self.env.steps.push(CalcStep {
                    label: "vram_breakdown".to_string(),
                    value: format!(
                        "weights={weights_gib:.3} GiB, kv={kv_gib:.3} GiB, overhead={overhead_pct:.1}%"
                    ),
                });
                EvalValue::with_unit(total_gib, Unit::GiB)
            }
            "kv_cache" => {
                require_arity(5)?;
                let layers = num_arg(0)?.num;
                let heads = num_arg(1)?.num;
                let head_dim = num_arg(2)?.num;
                let ctx_tokens = num_arg(3)?.num;
                let bytes_per_elem = num_arg(4)?.num;
                if layers <= 0.0
                    || heads <= 0.0
                    || head_dim <= 0.0
                    || ctx_tokens < 0.0
                    || bytes_per_elem <= 0.0
                {
                    return Err("kv_cache requires positive layers/heads/head_dim/bytes_per_elem and ctx_tokens >= 0".to_string());
                }
                let mib = (2.0 * layers * heads * head_dim * ctx_tokens * bytes_per_elem)
                    / 1_048_576.0;
                EvalValue::with_unit(mib, Unit::MiB)
            }
            "bw_time" => {
                require_arity(2)?;
                let size_gb = num_arg(0)?.num;
                let mbps = num_arg(1)?.num;
                if size_gb < 0.0 || mbps <= 0.0 {
                    return Err("bw_time(size_gb, mbps) requires size_gb >= 0 and mbps > 0".to_string());
                }
                let secs = (size_gb * 8_000.0) / mbps;
                EvalValue::with_unit(secs, Unit::Sec)
            }
            // Numeric calculus
            "diff" | "deriv" => {
                require_arity(2)?;
                let expr_str = match args.first() {
                    Some(ArgVal::Str(s)) => s.as_str(),
                    _ => return Err(format!("{name}(expr_str, x_val) requires a quoted expression string as first argument")),
                };
                let x = num_arg(1)?.num;
                let h = 1e-6 * x.abs().max(1.0);
                let f_plus = self.eval_subexpr_at_x(expr_str, x + h)?;
                let f_minus = self.eval_subexpr_at_x(expr_str, x - h)?;
                EvalValue::scalar((f_plus - f_minus) / (2.0 * h))
            }
            "integrate" => {
                if !(3..=4).contains(&args.len()) {
                    return Err(format!(
                        "integrate(expr_str, a, b[, steps]) expects 3 or 4 arguments, got {}",
                        args.len()
                    ));
                }
                let expr_str = match args.first() {
                    Some(ArgVal::Str(s)) => s.as_str(),
                    _ => return Err("integrate(expr_str, a, b) requires a quoted expression string as first argument".to_string()),
                };
                let a = num_arg(1)?.num;
                let b = num_arg(2)?.num;
                let raw_steps = if args.len() == 4 {
                    num_arg(3)?.as_i64_exact("integrate")?
                } else {
                    200
                };
                let mut steps = raw_steps.clamp(2, 2_000) as usize;
                if steps % 2 == 1 {
                    steps += 1;
                }
                let h = (b - a) / (steps as f64);
                let mut acc = self.eval_subexpr_at_x(expr_str, a)? + self.eval_subexpr_at_x(expr_str, b)?;
                for idx in 1..steps {
                    let x = a + (idx as f64) * h;
                    let w = if idx % 2 == 1 { 4.0 } else { 2.0 };
                    acc += w * self.eval_subexpr_at_x(expr_str, x)?;
                }
                EvalValue::scalar(acc * h / 3.0)
            }
            _ => return Err(format!("unknown function '{name}'")),
        };

        if !out.num.is_finite() {
            return Err(format!("function '{name}' produced non-finite result"));
        }
        Ok(out)
    }

    fn eval_subexpr_at_x(&mut self, expr_str: &str, x_val: f64) -> Result<f64, String> {
        if expr_str.len() > MAX_EXPR_BYTES {
            return Err("nested expression exceeds maximum length".to_string());
        }
        let sub_tokens = tokenize(expr_str)?;
        let mut sub_env = EvalEnv {
            vars: self.env.vars.clone(),
            var_exact: self.env.var_exact.clone(),
            var_units: self.env.var_units.clone(),
            steps: Vec::new(),
            precision: self.env.precision,
        };
        sub_env.vars.insert("x".to_string(), x_val);
        sub_env.var_exact.remove("x");
        sub_env.var_units.remove("x");
        let mut sub_parser = Parser::new(&sub_tokens, &mut sub_env, self.depth + 1);
        let val = sub_parser.parse_program()?;
        if !val.num.is_finite() {
            return Err(format!("nested expression evaluated to non-finite value at x={x_val}"));
        }
        Ok(val.num)
    }
}

// =========================================================================
// Helpers
// =========================================================================

fn resolve_constant(name: &str) -> Option<f64> {
    match name {
        "pi" | "PI" => Some(std::f64::consts::PI),
        "e" => Some(std::f64::consts::E),
        "tau" | "TAU" => Some(std::f64::consts::TAU),
        "phi" | "PHI" => Some((1.0 + 5.0_f64.sqrt()) * 0.5),
        "c" => Some(299_792_458.0),
        "G" => Some(6.674_30e-11),
        "h" => Some(6.626_070_15e-34),
        "kB" => Some(1.380_649e-23),
        "NA" => Some(6.022_140_76e23),
        _ => None,
    }
}

fn combine_additive(lhs: EvalValue, rhs: EvalValue, is_add: bool) -> Result<EvalValue, String> {
    match (lhs.unit, rhs.unit) {
        (None, None) => {
            let num = if is_add {
                lhs.num + rhs.num
            } else {
                lhs.num - rhs.num
            };
            if !num.is_finite() {
                return Err("arithmetic overflow".to_string());
            }
            let exact = match (lhs.exact_i64, rhs.exact_i64) {
                (Some(a), Some(b)) => {
                    if is_add {
                        a.checked_add(b)
                    } else {
                        a.checked_sub(b)
                    }
                }
                _ => None,
            };
            Ok(EvalValue {
                num,
                exact_i64: exact,
                unit: None,
                base_fmt: None,
            })
        }
        (Some(lu), Some(ru)) => {
            let rhs_in_lhs = Unit::convert(rhs.num, ru, lu)?;
            let num = if is_add {
                lhs.num + rhs_in_lhs
            } else {
                lhs.num - rhs_in_lhs
            };
            if !num.is_finite() {
                return Err("arithmetic overflow".to_string());
            }
            Ok(EvalValue::with_unit(num, lu))
        }
        (Some(u), None) | (None, Some(u)) => Err(format!(
            "cannot add or subtract unit '{}' with a dimensionless value",
            u.symbol()
        )),
    }
}

fn combine_mul(lhs: EvalValue, rhs: EvalValue) -> Result<EvalValue, String> {
    let unit = match (lhs.unit, rhs.unit) {
        (None, None) => None,
        (Some(u), None) | (None, Some(u)) => Some(u),
        (Some(lu), Some(ru)) => {
            return Err(format!(
                "multiplying two physical units '{}' * '{}' is not supported",
                lu.symbol(),
                ru.symbol()
            ));
        }
    };
    let num = lhs.num * rhs.num;
    if !num.is_finite() {
        return Err("multiplication overflow".to_string());
    }
    let exact = match (lhs.exact_i64, rhs.exact_i64) {
        (Some(a), Some(b)) => a.checked_mul(b),
        _ => None,
    };
    Ok(EvalValue {
        num,
        exact_i64: exact,
        unit,
        base_fmt: None,
    })
}

fn combine_div(lhs: EvalValue, rhs: EvalValue) -> Result<EvalValue, String> {
    if rhs.num == 0.0 {
        return Err("division by zero".to_string());
    }
    match (lhs.unit, rhs.unit) {
        (None, None) => {
            let num = lhs.num / rhs.num;
            if !num.is_finite() {
                return Err("division overflow".to_string());
            }
            let exact = match (lhs.exact_i64, rhs.exact_i64) {
                (Some(a), Some(b)) if b != 0 && a.checked_rem(b) == Some(0) => a.checked_div(b),
                _ => None,
            };
            Ok(EvalValue {
                num,
                exact_i64: exact,
                unit: None,
                base_fmt: None,
            })
        }
        (Some(lu), None) => {
            let num = lhs.num / rhs.num;
            if !num.is_finite() {
                return Err("division overflow".to_string());
            }
            Ok(EvalValue::with_unit(num, lu))
        }
        (Some(lu), Some(ru)) if lu.dimension() == ru.dimension() && lu.dimension() != Dimension::Temperature => {
            let rhs_in_lhs = Unit::convert(rhs.num, ru, lu)?;
            if rhs_in_lhs == 0.0 {
                return Err("division by zero".to_string());
            }
            let ratio = lhs.num / rhs_in_lhs;
            Ok(EvalValue {
                num: ratio,
                exact_i64: finite_exact_i64(ratio),
                unit: None,
                base_fmt: None,
            })
        }
        (lu, ru) => Err(format!(
            "unsupported unit division: '{}' / '{}'",
            lu.map_or("1", Unit::symbol),
            ru.map_or("1", Unit::symbol)
        )),
    }
}

fn eval_factorial(x: f64) -> Result<f64, String> {
    if !x.is_finite() || x < 0.0 || (x - x.round()).abs() > 1e-12 {
        return Err(format!("factorial requires a non-negative integer, got {x}"));
    }
    let n = x.round() as u64;
    if n > 170 {
        return Err(format!("factorial overflow: {n}! exceeds finite f64 (max 170!)"));
    }
    let mut acc = 1.0f64;
    for k in 2..=n {
        acc *= k as f64;
    }
    Ok(acc)
}

fn eval_comb(n: u64, k: u64) -> Result<f64, String> {
    let k = k.min(n - k);
    let mut acc = 1.0f64;
    for i in 1..=k {
        acc = acc * ((n - k + i) as f64) / (i as f64);
        if !acc.is_finite() {
            return Err(format!("comb({n}, {k}) overflowed finite f64"));
        }
    }
    Ok(acc.round())
}

fn eval_perm(n: u64, k: u64) -> Result<f64, String> {
    let mut acc = 1.0f64;
    for i in 0..k {
        acc *= (n - i) as f64;
        if !acc.is_finite() {
            return Err(format!("perm({n}, {k}) overflowed finite f64"));
        }
    }
    Ok(acc)
}

fn gcd_u64(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    a
}

fn finite_exact_i64(v: f64) -> Option<i64> {
    if !v.is_finite() {
        return None;
    }
    // f64 represents all integers up to 2^53 exactly; cap safely below i64::MAX (2^63 - 1).
    if v < (i64::MIN as f64) || v >= 9_223_372_036_854_775_808.0 {
        return None;
    }
    let rounded = v.round();
    if (v - rounded).abs() <= 1e-12 {
        Some(rounded as i64)
    } else {
        None
    }
}

fn format_bases(i: i64) -> BaseRepr {
    let sign = if i < 0 { "-" } else { "" };
    let mag = i.unsigned_abs();
    BaseRepr {
        dec: format!("{i}"),
        hex: format!("{sign}0x{mag:x}"),
        bin: format!("{sign}0b{mag:b}"),
        oct: format!("{sign}0o{mag:o}"),
    }
}

fn format_value(
    num: f64,
    exact_i: Option<i64>,
    unit: Option<Unit>,
    base_fmt: Option<BaseFmt>,
    precision: usize,
) -> String {
    if let (Some(fmt), Some(i)) = (base_fmt, exact_i) {
        let b = format_bases(i);
        return match fmt {
            BaseFmt::Dec => b.dec,
            BaseFmt::Hex => b.hex,
            BaseFmt::Bin => b.bin,
            BaseFmt::Oct => b.oct,
        };
    }

    let core = if let Some(i) = exact_i.filter(|_| num.abs() < 1e15) {
        format!("{i}")
    } else if num != 0.0 && (num.abs() >= 1e15 || num.abs() < 1e-9) {
        format!("{num:.precision$e}")
    } else {
        let mut s = format!("{num:.precision$}");
        if s.contains('.') {
            while s.ends_with('0') {
                s.pop();
            }
            if s.ends_with('.') {
                s.pop();
            }
        }
        if s == "-0" {
            "0".to_string()
        } else {
            s
        }
    };

    match unit {
        Some(u) => format!("{core} {}", u.symbol()),
        None => core,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f64, b: f64, eps: f64) -> bool {
        (a - b).abs() <= eps
    }

    #[test]
    fn arithmetic_precedence_and_right_associative_power() {
        let r1 = eval_expression("2 + 3 * 4 - 10 / 2");
        assert!(r1.ok, "{:?}", r1.error);
        assert_eq!(r1.value, 9.0);
        assert_eq!(r1.formatted, "9");

        let r2 = eval_expression("2^3^2");
        assert!(r2.ok, "{:?}", r2.error);
        assert_eq!(r2.value, 512.0);

        let r3 = eval_expression("-2^2 + (-2)^2 + 2^-3");
        assert!(r3.ok, "{:?}", r3.error);
        assert!(approx(r3.value, 0.125, 1e-12), "got {}", r3.value);
    }

    #[test]
    fn implicit_multiplication_scientific_notation_and_underscores() {
        let r1 = eval_expression("2pi");
        assert!(r1.ok, "{:?}", r1.error);
        assert!(approx(r1.value, std::f64::consts::TAU, 1e-12));

        let r2 = eval_expression("3(4 + 5)");
        assert!(r2.ok, "{:?}", r2.error);
        assert_eq!(r2.value, 27.0);

        let r3 = eval_expression("(2 + 3)(4 + 5)");
        assert!(r3.ok, "{:?}", r3.error);
        assert_eq!(r3.value, 45.0);

        let r4 = eval_expression("1_000_000 * 1.5e-6");
        assert!(r4.ok, "{:?}", r4.error);
        assert!(approx(r4.value, 1.5, 1e-12));

        let r5 = eval_expression("2e");
        assert!(r5.ok, "{:?}", r5.error);
        assert!(approx(r5.value, 2.0 * std::f64::consts::E, 1e-12));
    }

    #[test]
    fn factorial_and_combinatorics() {
        let r1 = eval_expression("5!");
        assert!(r1.ok, "{:?}", r1.error);
        assert_eq!(r1.value, 120.0);

        let r2 = eval_expression("0! + fact(6)");
        assert!(r2.ok, "{:?}", r2.error);
        assert_eq!(r2.value, 721.0);

        let r3 = eval_expression("comb(10, 3) + perm(5, 2) + gcd(48, 18) + lcm(12, 18)");
        assert!(r3.ok, "{:?}", r3.error);
        assert_eq!(r3.value, 120.0 + 20.0 + 6.0 + 36.0);
    }

    #[test]
    fn programmer_literals_bitwise_and_base_conversions() {
        let r1 = eval_expression("0xFF & 0b1010_0101");
        assert!(r1.ok, "{:?}", r1.error);
        assert_eq!(r1.value, 165.0);
        let bases = r1.bases.as_ref().expect("bases expected");
        assert_eq!(bases.hex, "0xa5");
        assert_eq!(bases.bin, "0b10100101");
        assert_eq!(bases.oct, "0o245");

        let r2 = eval_expression("(0o755 | 0x02) xor 0x0F");
        assert!(r2.ok, "{:?}", r2.error);
        assert_eq!(r2.value, ((0o755i64 | 0x02) ^ 0x0F) as f64);

        let r3 = eval_expression("(1 << 10) >> 2");
        assert!(r3.ok, "{:?}", r3.error);
        assert_eq!(r3.value, 256.0);

        let r4 = eval_expression("~0");
        assert!(r4.ok, "{:?}", r4.error);
        assert_eq!(r4.value, -1.0);

        let r5 = eval_expression("255 to hex");
        assert!(r5.ok, "{:?}", r5.error);
        assert_eq!(r5.formatted, "0xff");

        let r6 = eval_expression("0x1A to bin");
        assert!(r6.ok, "{:?}", r6.error);
        assert_eq!(r6.formatted, "0b11010");
    }

    #[test]
    fn multi_statement_let_and_reassignment() {
        let r = eval_expression("let x = 16; y = x * 2 + 1; y + 9");
        assert!(r.ok, "{:?}", r.error);
        assert_eq!(r.value, 42.0);
        assert_eq!(r.variables.get("x"), Some(&16.0));
        assert_eq!(r.variables.get("y"), Some(&33.0));
        assert_eq!(r.steps.len(), 2);

        let r_nl = eval_expression("let a = 10\nlet b = 20\na * b");
        assert!(r_nl.ok, "{:?}", r_nl.error);
        assert_eq!(r_nl.value, 200.0);
    }

    #[test]
    fn data_and_memory_unit_conversions() {
        let r1 = eval_expression("16 GiB in MiB");
        assert!(r1.ok, "{:?}", r1.error);
        assert_eq!(r1.value, 16_384.0);
        assert_eq!(r1.unit.as_deref(), Some("MiB"));
        assert_eq!(r1.formatted, "16384 MiB");

        let r2 = eval_expression("16 GiB in MB");
        assert!(r2.ok, "{:?}", r2.error);
        assert!(approx(r2.value, 17_179.869_184, 1e-6), "got {}", r2.value);

        let r3 = eval_expression("1 GiB + 512 MiB in GiB");
        assert!(r3.ok, "{:?}", r3.error);
        assert!(approx(r3.value, 1.5, 1e-12));

        let r4 = eval_expression("16 GiB / 512 MiB");
        assert!(r4.ok, "{:?}", r4.error);
        assert_eq!(r4.value, 32.0);
        assert_eq!(r4.unit, None);
    }

    #[test]
    fn temperature_unit_conversions() {
        let r1 = eval_expression("100 C in F");
        assert!(r1.ok, "{:?}", r1.error);
        assert!(approx(r1.value, 212.0, 1e-9));
        assert_eq!(r1.unit.as_deref(), Some("F"));

        let r2 = eval_expression("-40 C in F");
        assert!(r2.ok, "{:?}", r2.error);
        assert!(approx(r2.value, -40.0, 1e-9));

        let r3 = eval_expression("0 C in K");
        assert!(r3.ok, "{:?}", r3.error);
        assert!(approx(r3.value, 273.15, 1e-9));

        let r4 = eval_expression("32 F to C");
        assert!(r4.ok, "{:?}", r4.error);
        assert!(approx(r4.value, 0.0, 1e-9));
    }

    #[test]
    fn bandwidth_speed_time_length_mass_energy_power_angle_conversions() {
        let bw = eval_expression("1 Gbps in MB/s");
        assert!(bw.ok, "{:?}", bw.error);
        assert!(approx(bw.value, 125.0, 1e-9));
        assert_eq!(bw.unit.as_deref(), Some("MB/s"));

        let spd = eval_expression("100 km/h in m/s");
        assert!(spd.ok, "{:?}", spd.error);
        assert!(approx(spd.value, 27.777_777_778, 1e-6));

        let t = eval_expression("2.5 h in ms");
        assert!(t.ok, "{:?}", t.error);
        assert_eq!(t.value, 9_000_000.0);

        let len = eval_expression("10 km in mi");
        assert!(len.ok, "{:?}", len.error);
        assert!(approx(len.value, 6.213_711_922, 1e-6));

        let inch_conv = eval_expression("12 in in cm");
        assert!(inch_conv.ok, "{:?}", inch_conv.error);
        assert!(approx(inch_conv.value, 30.48, 1e-9));

        let ft_to_in = eval_expression("1 ft in in");
        assert!(ft_to_in.ok, "{:?}", ft_to_in.error);
        assert!(approx(ft_to_in.value, 12.0, 1e-9));

        let mass = eval_expression("1 kg in lb");
        assert!(mass.ok, "{:?}", mass.error);
        assert!(approx(mass.value, 2.204_622_621_8, 1e-6));

        let energy = eval_expression("1 kWh in kJ");
        assert!(energy.ok, "{:?}", energy.error);
        assert!(approx(energy.value, 3_600.0, 1e-9));

        let power = eval_expression("2.5 kW in W");
        assert!(power.ok, "{:?}", power.error);
        assert_eq!(power.value, 2_500.0);

        let ang = eval_expression("60 deg in rad");
        assert!(ang.ok, "{:?}", ang.error);
        assert!(approx(ang.value, std::f64::consts::PI / 3.0, 1e-12));
    }

    #[test]
    fn scientific_trig_log_and_constants() {
        let r1 = eval_expression("sin(30 deg) + cos(0) + ln(exp(2)) + log10(1000) + log2(64)");
        assert!(r1.ok, "{:?}", r1.error);
        assert!(approx(r1.value, 0.5 + 1.0 + 2.0 + 3.0 + 6.0, 1e-12));

        let r2 = eval_expression("sqrt(144) + cbrt(27) + abs(-7) + floor(3.9) + ceil(3.1) + round(3.6) + sign(-5)");
        assert!(r2.ok, "{:?}", r2.error);
        assert_eq!(r2.value, 12.0 + 3.0 + 7.0 + 3.0 + 4.0 + 4.0 - 1.0);

        let r3 = eval_expression("c");
        assert!(r3.ok);
        assert_eq!(r3.value, 299_792_458.0);

        let r4 = eval_expression("h * NA * kB * G * phi");
        assert!(r4.ok, "{:?}", r4.error);
        assert!(r4.value > 0.0);
    }

    #[test]
    fn statistics_clamp_lerp_and_shannon_entropy() {
        let r1 = eval_expression("mean(2, 4, 4, 4, 5, 5, 7, 9)");
        assert!(r1.ok, "{:?}", r1.error);
        assert_eq!(r1.value, 5.0);

        let r2 = eval_expression("std(2, 4, 4, 4, 5, 5, 7, 9)");
        assert!(r2.ok, "{:?}", r2.error);
        assert_eq!(r2.value, 2.0);

        let r3 = eval_expression("var(2, 4, 4, 4, 5, 5, 7, 9) + median(10, 2, 4, 8)");
        assert!(r3.ok, "{:?}", r3.error);
        assert_eq!(r3.value, 4.0 + 6.0);

        let r4 = eval_expression("clamp(15, 0, 10) + lerp(10, 20, 0.25) + min(9, 3, 7) + max(9, 3, 7) + sum(1, 2, 3)");
        assert!(r4.ok, "{:?}", r4.error);
        assert_eq!(r4.value, 10.0 + 12.5 + 3.0 + 9.0 + 6.0);

        let h1 = eval_expression("shannon_entropy(0.5, 0.5)");
        assert!(h1.ok, "{:?}", h1.error);
        assert!(approx(h1.value, 1.0, 1e-12));

        let h2 = eval_expression("shannon_entropy(0.25, 0.25, 0.25, 0.25)");
        assert!(h2.ok, "{:?}", h2.error);
        assert!(approx(h2.value, 2.0, 1e-12));
    }

    #[test]
    fn llm_vram_kv_cache_and_bandwidth_time() {
        let v = eval_expression("vram(4, 4, 4, 15)");
        assert!(v.ok, "{:?}", v.error);
        assert_eq!(v.unit.as_deref(), Some("GiB"));
        assert!(v.value > 2.0 && v.value < 3.5, "4B Q4 VRAM should fit in 4 GB, got {}", v.value);

        let kv = eval_expression("kv_cache(32, 8, 128, 4096, 2)");
        assert!(kv.ok, "{:?}", kv.error);
        assert_eq!(kv.value, 512.0);
        assert_eq!(kv.unit.as_deref(), Some("MiB"));

        let kv_gib = eval_expression("kv_cache(32, 8, 128, 4096, 2) in GiB");
        assert!(kv_gib.ok, "{:?}", kv_gib.error);
        assert!(approx(kv_gib.value, 0.5, 1e-12));

        let t = eval_expression("bw_time(1, 100)");
        assert!(t.ok, "{:?}", t.error);
        assert_eq!(t.value, 80.0);
        assert_eq!(t.unit.as_deref(), Some("s"));
    }

    #[test]
    fn numeric_diff_and_integrate() {
        let d = eval_expression("diff(\"x^3 + 2*x\", 3)");
        assert!(d.ok, "{:?}", d.error);
        assert!(approx(d.value, 29.0, 1e-5), "got {}", d.value);

        let integ = eval_expression("integrate(\"x^2\", 0, 3)");
        assert!(integ.ok, "{:?}", integ.error);
        assert!(approx(integ.value, 9.0, 1e-6), "got {}", integ.value);
    }

    #[test]
    fn precision_override_works() {
        let r = eval_request(&CalcRequest {
            expr: "pi".to_string(),
            precision: Some(4),
        });
        assert!(r.ok);
        assert_eq!(r.formatted, "3.1416");
    }

    #[test]
    fn capabilities_json_exposes_surface() {
        let caps = calc_capabilities_json();
        assert_eq!(caps["unsafeCode"], false);
        assert_eq!(caps["limits"]["maxRecursionDepth"], MAX_RECURSION_DEPTH);
        assert!(caps["functions"].as_array().is_some_and(|a| a.len() >= 30));
    }

    #[test]
    fn adversarial_empty_div_zero_and_domain_errors_fail_cleanly() {
        assert!(!eval_expression("").ok);
        assert!(!eval_expression("   ").ok);
        assert!(!eval_expression("1 / 0").ok);
        assert!(!eval_expression("5 % 0").ok);
        assert!(!eval_expression("sqrt(-4)").ok);
        assert!(!eval_expression("ln(0)").ok);
        assert!(!eval_expression("asin(2)").ok);
        assert!(!eval_expression("(-1)!").ok);
        assert!(!eval_expression("171!").ok);
        assert!(!eval_expression("10^400").ok);
        assert!(!eval_expression("1 << 64").ok);
        assert!(!eval_expression("1 << -1").ok);
    }

    #[test]
    fn adversarial_deep_nesting_oversize_and_incompatible_units_fail_cleanly() {
        let deep = format!("{}{}{}", "(".repeat(100), "1", ")".repeat(100));
        let r_deep = eval_expression(&deep);
        assert!(!r_deep.ok);
        assert!(
            r_deep.error.as_deref().unwrap_or("").contains("depth"),
            "{:?}",
            r_deep.error
        );

        let huge = "1+".repeat(5_000) + "1";
        assert!(!eval_expression(&huge).ok);

        let too_many_stmts = "1;".repeat(80);
        assert!(!eval_expression(&too_many_stmts).ok);

        let bad_conv = eval_expression("10 km in kg");
        assert!(!bad_conv.ok);
        assert!(
            bad_conv
                .error
                .as_deref()
                .unwrap_or("")
                .contains("incompatible"),
            "{:?}",
            bad_conv.error
        );

        assert!(!eval_expression("100 in F").ok);
        assert!(!eval_expression("0x").ok);
        assert!(!eval_expression("0b102").ok);
        assert!(!eval_expression("((1 + 2)").ok);
    }

    #[test]
    fn hyperbolic_atan2_and_two_arg_log() {
        let r = eval_expression("sinh(0) + cosh(0) + tanh(0) + atan2(1, 1) * 4 / pi + log(81, 3)");
        assert!(r.ok, "{:?}", r.error);
        assert!(approx(r.value, 6.0, 1e-12));
    }

    #[test]
    fn time_unit_min_does_not_conflict_with_min_function() {
        let r1 = eval_expression("5 min in s");
        assert!(r1.ok, "{:?}", r1.error);
        assert_eq!(r1.value, 300.0);

        let r2 = eval_expression("2min(10, 4)");
        assert!(r2.ok, "{:?}", r2.error);
        assert_eq!(r2.value, 8.0);
    }

    #[test]
    fn user_variables_shadow_constants_and_serialize_cleanly() {
        let r = eval_expression("let c = 10; let e = 5; c * e");
        assert!(r.ok, "{:?}", r.error);
        assert_eq!(r.value, 50.0);
        let serialized = serde_json::to_value(&r).expect("CalcResult must serialize to JSON");
        assert_eq!(serialized["ok"], true);
        assert_eq!(serialized["value"], 50.0);
        assert_eq!(serialized["bases"]["hex"], "0x32");
    }
}
