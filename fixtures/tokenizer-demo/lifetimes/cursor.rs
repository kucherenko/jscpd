pub struct Cursor<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> Cursor<'a> {
    pub fn word(&mut self) -> Option<&'a str> {
        let rest = &self.text[self.at..];
        let size = rest.find(' ').unwrap_or(rest.len());
        self.at += size + 1;
        (size > 0).then(|| &rest[..size])
    }
}
