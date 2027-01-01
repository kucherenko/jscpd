pub struct Reader<'src> {
    input: &'src str,
    pos: usize,
}

impl<'src> Reader<'src> {
    pub fn token(&mut self) -> Option<&'src str> {
        let tail = &self.input[self.pos..];
        let stop = tail.find(' ').unwrap_or(tail.len());
        self.pos += stop + 1;
        (stop > 0).then(|| &tail[..stop])
    }
}
