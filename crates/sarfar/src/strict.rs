//! A strict first reading of a JSON-RPC line (v0.78), before `serde_json`
//! reads it: a key written twice anywhere in a request is refused, never
//! settled by whichever reader comes last, and the exact text of each
//! value is kept, so that the `arguments` of `sarfar_call` reach SARFAR's
//! own strict reader as the client wrote them. It only finds structure;
//! `serde_json` still reads the values.

/// One value of the line, with where its text is.
pub enum Node {
    Object(Vec<(String, Node)>, (usize, usize)),
    Array(Vec<Node>, (usize, usize)),
    Leaf((usize, usize)),
}

impl Node {
    pub fn span(&self) -> (usize, usize) {
        match self {
            Node::Object(_, span) | Node::Array(_, span) | Node::Leaf(span) => *span,
        }
    }

    /// The member `key` of an object.
    pub fn get(&self, key: &str) -> Option<&Node> {
        match self {
            Node::Object(members, _) => members.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    /// The first key written twice in one object, with the path of the
    /// object (`params.arguments`), at any depth.
    pub fn duplicate(&self) -> Option<(String, String)> {
        self.duplicate_at("")
    }

    fn duplicate_at(&self, path: &str) -> Option<(String, String)> {
        match self {
            Node::Object(members, _) => {
                // Each key is looked up once (v0.80): comparing it with
                // every key before it took time in the square of their
                // number, minutes for a request of a few megabytes.
                let mut seen = std::collections::HashSet::with_capacity(members.len());
                for (key, _) in members {
                    if !seen.insert(key.as_str()) {
                        return Some((key.clone(), path.to_string()));
                    }
                }
                members.iter().find_map(|(key, value)| {
                    let inner = if path.is_empty() {
                        key.clone()
                    } else {
                        format!("{path}.{key}")
                    };
                    value.duplicate_at(&inner)
                })
            }
            Node::Array(items, _) => items
                .iter()
                .enumerate()
                .find_map(|(i, item)| item.duplicate_at(&format!("{path}[{i}]"))),
            Node::Leaf(_) => None,
        }
    }
}

/// Deeper than this, the line is not read: `serde_json`'s own limit is
/// far below it.
const MAX_DEPTH: u32 = 1000;

/// Read `text` as one JSON value, or `None` if it is not one.
pub fn parse(text: &[u8]) -> Option<Node> {
    let mut reader = Reader { text, pos: 0 };
    let node = reader.value(0)?;
    reader.space();
    (reader.pos == text.len()).then_some(node)
}

struct Reader<'a> {
    text: &'a [u8],
    pos: usize,
}

impl Reader<'_> {
    fn space(&mut self) {
        while matches!(self.text.get(self.pos), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }

    fn value(&mut self, depth: u32) -> Option<Node> {
        if depth > MAX_DEPTH {
            return None;
        }
        self.space();
        let start = self.pos;
        match *self.text.get(self.pos)? {
            b'{' => {
                self.pos += 1;
                let mut members = Vec::new();
                self.space();
                if self.text.get(self.pos) == Some(&b'}') {
                    self.pos += 1;
                } else {
                    loop {
                        self.space();
                        let key = self.string()?;
                        self.space();
                        if self.text.get(self.pos) != Some(&b':') {
                            return None;
                        }
                        self.pos += 1;
                        let value = self.value(depth + 1)?;
                        members.push((key, value));
                        self.space();
                        match *self.text.get(self.pos)? {
                            b',' => self.pos += 1,
                            b'}' => {
                                self.pos += 1;
                                break;
                            }
                            _ => return None,
                        }
                    }
                }
                Some(Node::Object(members, (start, self.pos)))
            }
            b'[' => {
                self.pos += 1;
                let mut items = Vec::new();
                self.space();
                if self.text.get(self.pos) == Some(&b']') {
                    self.pos += 1;
                } else {
                    loop {
                        items.push(self.value(depth + 1)?);
                        self.space();
                        match *self.text.get(self.pos)? {
                            b',' => self.pos += 1,
                            b']' => {
                                self.pos += 1;
                                break;
                            }
                            _ => return None,
                        }
                    }
                }
                Some(Node::Array(items, (start, self.pos)))
            }
            b'"' => {
                self.string()?;
                Some(Node::Leaf((start, self.pos)))
            }
            _ => {
                while matches!(
                    self.text.get(self.pos),
                    Some(b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9' | b'a'..=b'z')
                ) {
                    self.pos += 1;
                }
                (self.pos > start).then_some(Node::Leaf((start, self.pos)))
            }
        }
    }

    /// A string, its escapes decoded, so `"a"` and `"\u0061"` are one key.
    fn string(&mut self) -> Option<String> {
        if self.text.get(self.pos) != Some(&b'"') {
            return None;
        }
        let start = self.pos;
        self.pos += 1;
        loop {
            match *self.text.get(self.pos)? {
                b'"' => {
                    self.pos += 1;
                    break;
                }
                b'\\' => self.pos += 2,
                _ => self.pos += 1,
            }
        }
        let raw = std::str::from_utf8(self.text.get(start..self.pos)?).ok()?;
        serde_json::from_str(raw).ok()
    }
}
