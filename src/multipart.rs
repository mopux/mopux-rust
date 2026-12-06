use crate::{Body, Error};

/// An in-memory file for a task attachment or comment.
pub struct Upload<'a> {
    pub filename: &'a str,
    pub content_type: &'a str,
    pub bytes: &'a [u8],
}

/// Multipart fields and attachments for a comment.
///
/// Use `comment` for text and repeat `mentions[]`, `media_ids[]`, or `files[]`
/// for array fields.
#[derive(Default)]
pub struct Multipart<'a> {
    fields: Vec<(&'a str, &'a str)>,
    files: Vec<(&'a str, Upload<'a>)>,
}

impl<'a> Multipart<'a> {
    pub fn field(&mut self, name: &'a str, value: &'a str) -> &mut Self {
        self.fields.push((name, value));
        self
    }

    pub fn file(&mut self, name: &'a str, file: Upload<'a>) -> &mut Self {
        self.files.push((name, file));
        self
    }

    pub(crate) fn encode(&self) -> Result<Body, Error> {
        use std::io::Write;

        let mut random = [0; 16];
        getrandom::fill(&mut random).map_err(|_| Error::InvalidMultipart)?;
        let boundary = format!("mopux-{:032x}", u128::from_be_bytes(random));
        let mut bytes = Vec::new();

        for &(name, value) in &self.fields {
            let name = quoted_parameter(name)?;
            write!(
                bytes,
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            )
            .map_err(|_| Error::InvalidMultipart)?;
        }
        for (name, file) in &self.files {
            let name = quoted_parameter(name)?;
            let filename = quoted_parameter(file.filename)?;
            let content_type = file.content_type;
            if content_type.is_empty()
                || content_type
                    .bytes()
                    .any(|byte| !byte.is_ascii_graphic() && byte != b' ')
            {
                return Err(Error::InvalidMultipart);
            }
            write!(
                bytes,
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"; filename=\"{filename}\"\r\nContent-Type: {content_type}\r\n\r\n"
            )
            .map_err(|_| Error::InvalidMultipart)?;
            bytes.extend_from_slice(file.bytes);
            bytes.extend_from_slice(b"\r\n");
        }
        write!(bytes, "--{boundary}--\r\n").map_err(|_| Error::InvalidMultipart)?;
        Ok(Body::Encoded(
            format!("multipart/form-data; boundary={boundary}"),
            bytes,
        ))
    }
}

fn quoted_parameter(value: &str) -> Result<String, Error> {
    if value.is_empty() || value.chars().any(char::is_control) {
        return Err(Error::InvalidMultipart);
    }
    Ok(value.replace('\\', "\\\\").replace('"', "\\\""))
}
