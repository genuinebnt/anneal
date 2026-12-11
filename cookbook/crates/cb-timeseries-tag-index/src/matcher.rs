//! Label matchers. A series that has no label `name` is treated as having `name=""`, which decides what `!=` and `!~` select.

#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Eq,
    Ne,
    Re,
    NRe,
}

#[derive(Clone, Debug)]
pub struct Matcher {
    pub name: String,
    pub op: Op,
    pub value: String,
    re: Option<Regex>,
}

impl Matcher {
    pub fn new(name: &str, op: Op, value: &str) -> Result<Matcher, String> {
        let re = match op {
            Op::Re | Op::NRe => Some(Regex::new(value)?),
            _ => None,
        };
        Ok(Matcher { name: name.into(), op, value: value.into(), re })
    }

    pub fn eq(name: &str, value: &str) -> Matcher {
        Matcher::new(name, Op::Eq, value).unwrap()
    }
    pub fn ne(name: &str, value: &str) -> Matcher {
        Matcher::new(name, Op::Ne, value).unwrap()
    }
    pub fn re(name: &str, pat: &str) -> Matcher {
        Matcher::new(name, Op::Re, pat).unwrap()
    }
    pub fn nre(name: &str, pat: &str) -> Matcher {
        Matcher::new(name, Op::NRe, pat).unwrap()
    }

    pub fn matches(&self, v: &str) -> bool {
        match self.op {
            Op::Eq => v == self.value,
            Op::Ne => v != self.value,
            Op::Re => self.re.as_ref().unwrap().is_match(v),
            Op::NRe => !self.re.as_ref().unwrap().is_match(v),
        }
    }
}

// ---- a small regex: literals, `.`, `*`, `+`, `?`, `|`, `\` escapes; anchored at both ends ---------------------------------------------

#[derive(Clone, Debug)]
enum Atom {
    Lit(char),
    Any,
}

#[derive(Clone, Debug, Copy, PartialEq)]
enum Quant {
    One,
    Star,
    Plus,
    Opt,
}

#[derive(Clone, Debug)]
pub struct Regex {
    alts: Vec<Vec<(Atom, Quant)>>,
}

impl Regex {
    pub fn new(pat: &str) -> Result<Regex, String> {
        let mut alts = vec![Vec::new()];
        let mut chars = pat.chars().peekable();
        while let Some(c) = chars.next() {
            let atom = match c {
                '|' => {
                    alts.push(Vec::new());
                    continue;
                }
                '.' => Atom::Any,
                '\\' => Atom::Lit(chars.next().ok_or("dangling backslash")?),
                '*' | '+' | '?' => return Err(format!("nothing to repeat before '{c}'")),
                '(' | ')' | '[' | ']' | '{' | '}' => return Err(format!("'{c}' is not supported by this small regex")),
                c => Atom::Lit(c),
            };
            let q = match chars.peek() {
                Some('*') => Quant::Star,
                Some('+') => Quant::Plus,
                Some('?') => Quant::Opt,
                _ => Quant::One,
            };
            if q != Quant::One {
                chars.next();
            }
            alts.last_mut().unwrap().push((atom, q));
        }
        Ok(Regex { alts })
    }

    pub fn is_match(&self, s: &str) -> bool {
        let s: Vec<char> = s.chars().collect();
        self.alts.iter().any(|a| run(a, 0, &s, 0))
    }
}

fn one(a: &Atom, c: char) -> bool {
    match a {
        Atom::Any => true,
        Atom::Lit(x) => *x == c,
    }
}

fn run(p: &[(Atom, Quant)], i: usize, s: &[char], j: usize) -> bool {
    if i == p.len() {
        return j == s.len();
    }
    let (a, q) = &p[i];
    match q {
        Quant::One => j < s.len() && one(a, s[j]) && run(p, i + 1, s, j + 1),
        Quant::Opt => run(p, i + 1, s, j) || (j < s.len() && one(a, s[j]) && run(p, i + 1, s, j + 1)),
        Quant::Star | Quant::Plus => {
            let min = (*q == Quant::Plus) as usize;
            let mut k = 0;
            while j + k < s.len() && one(a, s[j + k]) {
                k += 1;
            }
            (min..=k).rev().any(|take| run(p, i + 1, s, j + take))
        }
    }
}
