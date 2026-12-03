const BASE36_RADIX: u32 = 36;
const HEX_RADIX: u32 = 16;
pub(crate) const ID_COUNT: usize = (BASE36_RADIX * BASE36_RADIX) as usize;

/// `00`부터 `ZZ`까지의 36진수 오브젝트 ID. 대소문자는 구분하지 않는다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct ObjId(u16);

impl ObjId {
    pub(crate) const NULL: Self = Self(0);

    pub(crate) fn parse(text: &str) -> Option<Self> {
        let [high, low] = text.as_bytes() else {
            return None;
        };
        let digit = |byte: &u8| char::from(*byte).to_digit(BASE36_RADIX);
        let value = digit(high)? * BASE36_RADIX + digit(low)?;
        Some(Self(value as u16))
    }

    pub(crate) fn from_value(value: u16) -> Self {
        Self(value)
    }

    pub(crate) fn index(self) -> usize {
        usize::from(self.0)
    }

    pub(crate) fn value(self) -> u16 {
        self.0
    }
}

impl std::fmt::Display for ObjId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let digit = |value: u16| {
            char::from_digit(u32::from(value), BASE36_RADIX)
                .unwrap_or('?')
                .to_ascii_uppercase()
        };
        let radix = BASE36_RADIX as u16;
        write!(f, "{}{}", digit(self.0 / radix), digit(self.0 % radix))
    }
}

pub(crate) fn parse_hex_byte(text: &str) -> Option<u8> {
    if text.len() != 2 {
        return None;
    }
    u8::from_str_radix(text, HEX_RADIX).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_base36_case_insensitively() {
        assert_eq!(ObjId::parse("0A").map(ObjId::value), Some(10));
        assert_eq!(ObjId::parse("zz").map(ObjId::value), Some(1295));
        assert_eq!(ObjId::parse("Zz"), ObjId::parse("ZZ"));
        assert_eq!(ObjId::parse("0"), None);
        assert_eq!(ObjId::parse("0!"), None);
    }

    #[test]
    fn displays_as_uppercase_pair() {
        assert_eq!(
            ObjId::parse("a1").map(|id| id.to_string()),
            Some("A1".into())
        );
    }

    #[test]
    fn parses_hex_byte() {
        assert_eq!(parse_hex_byte("F0"), Some(240));
        assert_eq!(parse_hex_byte("f0"), Some(240));
        assert_eq!(parse_hex_byte("G0"), None);
    }
}
