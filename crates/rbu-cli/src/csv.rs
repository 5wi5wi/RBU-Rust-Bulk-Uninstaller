//! Minimal RFC 4180 CSV output.

pub fn escape(value: &str) -> String {
    if value.contains([',', '"', '\r', '\n']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

pub fn line(values: &[String]) -> String {
    let mut fields = Vec::with_capacity(values.len());
    for value in values {
        fields.push(escape(value));
    }
    fields.join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_commas_quotes_and_newlines() {
        assert_eq!(escape("plain"), "plain");
        assert_eq!(escape("a,b"), "\"a,b\"");
        assert_eq!(escape("a\"b"), "\"a\"\"b\"");
        assert_eq!(escape("a\r\nb"), "\"a\r\nb\"");
    }

    #[test]
    fn joins_fields() {
        assert_eq!(line(&["a".into(), "b,c".into(), "d".into()]), "a,\"b,c\",d");
    }
}
