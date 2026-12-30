use std::io::{self, BufRead, Read, Write};

use serde_json::Value;

const LENGTH_HEADER: &str = "content-length";

/// Reads one message, or `None` once the server has closed its output.
pub fn read_message(input: &mut impl BufRead) -> io::Result<Option<Value>> {
    let mut length = None;
    loop {
        let mut line = String::new();
        if input.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case(LENGTH_HEADER)
        {
            length = value.trim().parse::<u64>().ok();
        }
    }
    let length = length.ok_or_else(|| invalid_data("a message has no length"))?;
    let mut body = Vec::new();
    if input.take(length).read_to_end(&mut body)? as u64 != length {
        return Ok(None);
    }
    serde_json::from_slice(&body).map(Some).map_err(invalid_data)
}

pub fn write_message(output: &mut impl Write, message: &Value) -> io::Result<()> {
    let body = message.to_string();
    write!(output, "Content-Length: {}\r\n\r\n{body}", body.len())?;
    output.flush()
}

fn invalid_data(error: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn messages_are_read_back_one_by_one() {
        let messages = [json!({"text": "größer"}), json!([1, 2])];
        let mut bytes = Vec::new();
        for message in &messages {
            write_message(&mut bytes, message).unwrap();
        }
        let mut input = bytes.as_slice();
        for message in messages {
            assert_eq!(read_message(&mut input).unwrap(), Some(message));
        }
        assert_eq!(read_message(&mut input).unwrap(), None);
    }

    #[test]
    fn other_headers_are_skipped_and_broken_input_is_an_error() {
        let mut typed: &[u8] = b"Content-Type: x\r\ncontent-length: 2\r\n\r\n{}";
        assert_eq!(read_message(&mut typed).unwrap(), Some(json!({})));
        assert!(read_message(&mut &b"hello\r\n\r\n{}"[..]).is_err());
        assert_eq!(read_message(&mut &b"Content-Length: 9\r\n\r\n{}"[..]).unwrap(), None);
    }
}
