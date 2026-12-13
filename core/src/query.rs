//! A query (doc/fsch_core.md#a-query): what a person typed in the search field, how it is read (the
//! names or the whole paths, files or folders or both, words or regular expressions, case), and the
//! conditions of the advanced panel, a logic expression of the kit's form
//! (`{ op: and|or|not, itemList }`, leaves of this app's own). Compiled once, judged against every
//! entry of the index.
//!
//! The words typed:
//!
//! ```text
//! report 2026          both words, in any order (a space is AND)
//! "annual report"      the words together, the space kept
//! jpg|png              either (a | between words, or standing alone: a | b)
//! !draft               not this word
//! *.pdf  ab?d          wildcards: the whole name (or path) matched, * any run, ? one character
//! photos/2026          a word holding / or \ is matched against the path, whichever the setting
//! ext:pdf;docx  file:  folder:  name:x  path:x  regex:x      a word of a kind
//! ```
//!
//! With regular expressions on, every word is one (still joined by spaces; `\s` or quotes for a
//! space, `|` inside a word its own alternation).

use memchr::memmem::Finder;
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{Result, invalid};
use crate::tree::{Entry, lower_of};
use crate::walk::glob_regex_text;

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Query {
    pub text: String,
    /// name | path: what a word is matched against
    pub target: String,
    /// all | file | folder
    pub kind: String,
    pub is_regex: bool,
    pub is_case: bool,
    /// the conditions of the advanced panel: a logic expression, or null
    pub expr: Option<Value>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Field {
    Name,
    Path,
    Folder,
}

enum Test {
    Contains { finder: Finder<'static>, is_case: bool, has_sep: bool },
    Regex(Regex),
}

#[derive(Clone, Copy)]
enum Cmp {
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
}

impl Cmp {
    fn of(said: &str) -> Option<Cmp> {
        Some(match said {
            "<" | "lt" => Cmp::Lt,
            "<=" | "le" => Cmp::Le,
            ">" | "gt" => Cmp::Gt,
            ">=" | "ge" => Cmp::Ge,
            "=" | "==" | "eq" => Cmp::Eq,
            _ => return None,
        })
    }
    fn holds<T: PartialOrd>(&self, value: T, bound: T) -> bool {
        match self {
            Cmp::Lt => value < bound,
            Cmp::Le => value <= bound,
            Cmp::Gt => value > bound,
            Cmp::Ge => value >= bound,
            Cmp::Eq => value == bound,
        }
    }
}

enum Leaf {
    Text { field: Field, test: Test },
    Kind { is_dir: bool },
    Ext { list: Vec<String> },
    Size { cmp: Cmp, value: u64 },
    Modified { cmp: Cmp, value: i64 },
    Under { lower: String, is_deep: bool },
}

enum Node {
    All(Vec<Node>),
    Any(Vec<Node>),
    Not(Box<Node>),
    Leaf(Leaf),
}

/// what a search reads of one entry
pub struct Item<'a> {
    pub name: &'a str,
    pub lower: &'a str,
    /// the path of its folder as shown, and in lower case ("" when the query reads no path)
    pub folder: &'a str,
    pub folder_lower: &'a str,
    pub entry: &'a Entry,
}

/// where the words matched in what is shown, marked there (doc/fsch_impl_ui.md#marks)
struct Mark {
    field: Field,
    regex: Regex,
}

pub struct Compiled {
    node: Option<Node>,
    sep: char,
    /// a condition reads the path of the folder: the folders' paths are made for the search
    pub is_folder_read: bool,
    mark_list: Vec<Mark>,
}

const FUNC_LIST: [&str; 6] = ["ext", "file", "folder", "name", "path", "regex"];

#[derive(Debug)]
enum Token {
    Or,
    Word { text: String, is_not: bool, func: Option<String>, is_quoted: bool },
}

fn tokenize(text: &str) -> Vec<Token> {
    let char_list: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut at = 0;
    while at < char_list.len() {
        if char_list[at].is_whitespace() {
            at += 1;
            continue;
        }
        if char_list[at] == '|' && char_list.get(at + 1).is_none_or(|next| next.is_whitespace()) {
            out.push(Token::Or);
            at += 1;
            continue;
        }
        let mut is_not = false;
        if char_list[at] == '!' && char_list.get(at + 1).is_some_and(|next| !next.is_whitespace()) {
            is_not = true;
            at += 1;
        }
        // a word of a kind: its name and a colon (a drive's letter, C:, is no kind)
        let mut func = None;
        let word_start = at;
        let mut scan = at;
        while scan < char_list.len() && char_list[scan].is_ascii_alphabetic() {
            scan += 1;
        }
        if scan < char_list.len() && char_list[scan] == ':' {
            let name: String = char_list[word_start..scan].iter().collect::<String>().to_lowercase();
            if FUNC_LIST.contains(&name.as_str()) {
                func = Some(name);
                at = scan + 1;
            }
        }
        let mut word = String::new();
        let mut is_quoted = false;
        while at < char_list.len() && !char_list[at].is_whitespace() {
            if char_list[at] == '"' {
                is_quoted = true;
                at += 1;
                while at < char_list.len() && char_list[at] != '"' {
                    word.push(char_list[at]);
                    at += 1;
                }
                at += 1;
                continue;
            }
            word.push(char_list[at]);
            at += 1;
        }
        out.push(Token::Word { text: word, is_not, func, is_quoted });
    }
    out
}

fn regex_make(text: &str, is_case: bool) -> Result<Regex> {
    RegexBuilder::new(text).case_insensitive(!is_case).size_limit(1 << 22).build().map_err(|error| invalid(format!("{text} is no regular expression this reads: {error}")))
}

fn has_wildcard(text: &str) -> bool {
    text.contains('*') || text.contains('?')
}

fn has_sep(text: &str) -> bool {
    text.contains('/') || text.contains('\\')
}

impl Compiled {
    pub fn new(query: &Query, sep: char) -> Result<Compiled> {
        let mut compiled = Compiled { node: None, sep, is_folder_read: false, mark_list: Vec::new() };
        let mut all = Vec::new();
        let target = if query.target == "path" { Field::Path } else { Field::Name };
        // the words typed
        let mut group_list: Vec<Vec<Node>> = Vec::new();
        let mut is_or_next = false;
        for token in tokenize(&query.text) {
            match token {
                Token::Or => is_or_next = true,
                Token::Word { text, is_not, func, is_quoted } => {
                    let Some(node) = compiled.word_node(&text, func.as_deref(), is_quoted, is_not, target, query)? else { continue };
                    let node = if is_not { Node::Not(Box::new(node)) } else { node };
                    match group_list.last_mut() {
                        Some(group) if is_or_next => group.push(node),
                        _ => group_list.push(vec![node]),
                    }
                    is_or_next = false;
                }
            }
        }
        for mut group in group_list {
            all.push(if group.len() == 1 { group.pop().unwrap() } else { Node::Any(group) });
        }
        match query.kind.as_str() {
            "file" => all.push(Node::Leaf(Leaf::Kind { is_dir: false })),
            "folder" => all.push(Node::Leaf(Leaf::Kind { is_dir: true })),
            _ => {}
        }
        if let Some(expr) = &query.expr {
            if let Some(node) = compiled.expr_node(expr, true)? {
                all.push(node);
            }
        }
        compiled.node = match all.len() {
            0 => None,
            1 => all.pop(),
            _ => Some(Node::All(all)),
        };
        Ok(compiled)
    }

    /// a word typed: a condition, or nothing (an empty word)
    fn word_node(&mut self, text: &str, func: Option<&str>, is_quoted: bool, is_not: bool, target: Field, query: &Query) -> Result<Option<Node>> {
        let is_case = query.is_case;
        match func {
            Some("ext") => {
                let list: Vec<String> = text.split([';', ',']).map(|one| one.trim().trim_start_matches('.').to_lowercase()).filter(|one| !one.is_empty()).collect();
                return Ok((!list.is_empty()).then_some(Node::Leaf(Leaf::Ext { list })));
            }
            Some("file") | Some("folder") => {
                let kind = Node::Leaf(Leaf::Kind { is_dir: func == Some("folder") });
                if text.is_empty() {
                    return Ok(Some(kind));
                }
                let name = self.text_node(text, Field::Name, query.is_regex, is_quoted, is_case, !is_not)?;
                return Ok(Some(Node::All(vec![kind, name])));
            }
            Some("regex") => {
                if text.is_empty() {
                    return Ok(None);
                }
                return Ok(Some(self.leaf_text(target, Test::Regex(regex_make(&self.path_regex(text, target), is_case)?), !is_not)));
            }
            Some("name") | Some("path") => {
                if text.is_empty() {
                    return Ok(None);
                }
                let field = if func == Some("path") { Field::Path } else { Field::Name };
                return Ok(Some(self.text_node(text, field, query.is_regex, is_quoted, is_case, !is_not)?));
            }
            _ => {}
        }
        if text.is_empty() {
            return Ok(None);
        }
        // a word holding a separator is matched against the path, / and \ alike (in a regular expression
        // a \ escapes: a / alone says the path there, and stands for the system's separator)
        let field = if (query.is_regex && text.contains('/')) || (!query.is_regex && has_sep(text)) { Field::Path } else { target };
        // a|b inside a word: either
        if !query.is_regex && !is_quoted && text.contains('|') {
            let list: Vec<Node> = text.split('|').filter(|one| !one.is_empty()).map(|one| self.text_node(one, if has_sep(one) { Field::Path } else { target }, false, false, is_case, !is_not)).collect::<Result<_>>()?;
            return Ok(match list.len() {
                0 => None,
                1 => list.into_iter().next(),
                _ => Some(Node::Any(list)),
            });
        }
        Ok(Some(self.text_node(text, field, query.is_regex, is_quoted, is_case, !is_not)?))
    }

    /// on Windows a / typed in a regular expression of a path means its separator
    fn path_regex(&self, text: &str, field: Field) -> String {
        if self.sep == '\\' && field != Field::Name { text.replace('/', "\\\\") } else { text.to_string() }
    }

    fn text_node(&mut self, text: &str, field: Field, is_regex: bool, is_quoted: bool, is_case: bool, is_marked: bool) -> Result<Node> {
        let test = if is_regex {
            Test::Regex(regex_make(&self.path_regex(text, field), is_case)?)
        } else if !is_quoted && has_wildcard(text) {
            let text = if field == Field::Name { text.to_string() } else { self.sep_native(text) };
            Test::Regex(regex_make(&format!("^{}$", glob_regex_text(&text)), is_case)?)
        } else {
            self.contains_test(text, field, is_case)
        };
        Ok(self.leaf_text(field, test, is_marked))
    }

    fn sep_native(&self, text: &str) -> String {
        text.chars().map(|one| if one == '/' || one == '\\' { self.sep } else { one }).collect()
    }

    fn contains_test(&self, text: &str, field: Field, is_case: bool) -> Test {
        let text = if field == Field::Name { text.to_string() } else { self.sep_native(text) };
        let needle = if is_case { text.clone() } else { lower_of(&text) };
        Test::Contains { has_sep: needle.contains(self.sep), finder: Finder::new(needle.as_bytes()).into_owned(), is_case }
    }

    fn leaf_text(&mut self, field: Field, test: Test, is_marked: bool) -> Node {
        if field != Field::Name {
            self.is_folder_read = true;
        }
        if is_marked {
            let regex = match &test {
                Test::Regex(regex) => Some(regex.clone()),
                Test::Contains { finder, is_case, .. } => {
                    let text = String::from_utf8_lossy(finder.needle()).to_string();
                    regex_make(&regex::escape(&text), *is_case).ok()
                }
            };
            if let Some(regex) = regex {
                self.mark_list.push(Mark { field, regex });
            }
        }
        Node::Leaf(Leaf::Text { field, test })
    }

    /// a node of the advanced panel's expression: groups of the kit's logic expression, leaves of this app
    fn expr_node(&mut self, value: &Value, is_marked: bool) -> Result<Option<Node>> {
        let op = value["op"].as_str().unwrap_or("");
        if matches!(op, "and" | "or" | "not") {
            let mut list = Vec::new();
            for item in value["itemList"].as_array().into_iter().flatten() {
                if let Some(node) = self.expr_node(item, is_marked != (op == "not"))? {
                    list.push(node);
                }
            }
            if list.is_empty() {
                return Ok(None);
            }
            return Ok(Some(match op {
                "and" => Node::All(list),
                "or" => Node::Any(list),
                _ => {
                    if list.len() != 1 {
                        return Err(invalid("NOT takes exactly one item: put a group inside it to negate several"));
                    }
                    Node::Not(Box::new(list.pop().unwrap()))
                }
            }));
        }
        self.expr_leaf(value, is_marked)
    }

    fn expr_leaf(&mut self, value: &Value, is_marked: bool) -> Result<Option<Node>> {
        let field = value["field"].as_str().unwrap_or("");
        let op = value["op"].as_str().unwrap_or("");
        let said = value["value"].as_str().unwrap_or("").trim().to_string();
        let is_case = value["isCase"].as_bool().unwrap_or(false);
        let amount = value["amount"].as_f64().or_else(|| value["amount"].as_str().and_then(|text| text.trim().parse().ok()));
        match field {
            "name" | "path" | "folder" => {
                if said.is_empty() {
                    return Ok(None);
                }
                let field = match field {
                    "name" => Field::Name,
                    "path" => Field::Path,
                    _ => Field::Folder,
                };
                let text = if field == Field::Name { said.clone() } else { self.sep_native(&said) };
                let test = match op {
                    "is" => Test::Regex(regex_make(&format!("^{}$", regex::escape(&text)), is_case)?),
                    "startsWith" => Test::Regex(regex_make(&format!("^{}", regex::escape(&text)), is_case)?),
                    "endsWith" => Test::Regex(regex_make(&format!("{}$", regex::escape(&text)), is_case)?),
                    "wildcard" => Test::Regex(regex_make(&format!("^{}$", glob_regex_text(&text)), is_case)?),
                    "regex" => Test::Regex(regex_make(&self.path_regex(&said, field), is_case)?),
                    _ => self.contains_test(&said, field, is_case),
                };
                Ok(Some(self.leaf_text(field, test, is_marked)))
            }
            "ext" => {
                let list: Vec<String> = said.split([';', ',', ' ']).map(|one| one.trim().trim_start_matches('.').to_lowercase()).filter(|one| !one.is_empty()).collect();
                Ok((!list.is_empty()).then_some(Node::Leaf(Leaf::Ext { list })))
            }
            "kind" => Ok(match said.as_str() {
                "file" => Some(Node::Leaf(Leaf::Kind { is_dir: false })),
                "folder" => Some(Node::Leaf(Leaf::Kind { is_dir: true })),
                _ => None,
            }),
            "size" => {
                let Some(amount) = amount else { return Ok(None) };
                let cmp = Cmp::of(op).ok_or_else(|| invalid(format!("a size is compared by <, <=, >, >= or =, not {op}")))?;
                let unit = match value["unit"].as_str().unwrap_or("B").to_ascii_uppercase().as_str() {
                    "KB" => 1024.0,
                    "MB" => 1024.0 * 1024.0,
                    "GB" => 1024.0 * 1024.0 * 1024.0,
                    "TB" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
                    _ => 1.0,
                };
                Ok(Some(Node::Leaf(Leaf::Size { cmp, value: (amount * unit).max(0.0) as u64 })))
            }
            "modified" => {
                let (cmp, bound) = match op {
                    "within" => {
                        let Some(amount) = amount else { return Ok(None) };
                        let hour = match value["unit"].as_str().unwrap_or("day") {
                            "hour" => 1.0,
                            "week" => 24.0 * 7.0,
                            "month" => 24.0 * 30.0,
                            "year" => 24.0 * 365.0,
                            _ => 24.0,
                        };
                        (Cmp::Ge, crate::util::ms_now() - (amount * hour * 3600.0 * 1000.0) as i64)
                    }
                    "after" | "before" => {
                        if said.is_empty() {
                            return Ok(None);
                        }
                        let day = chrono::NaiveDate::parse_from_str(&said, "%Y-%m-%d").map_err(|_| invalid(format!("{said} is no date of the form 2026-12-31")))?;
                        let ms = day.and_hms_opt(0, 0, 0).and_then(|time| time.and_local_timezone(chrono::Local).earliest()).map(|time| time.timestamp_millis()).unwrap_or(0);
                        // after a day: from the next day on; before a day: until it began
                        if op == "after" { (Cmp::Ge, ms + 24 * 3600 * 1000) } else { (Cmp::Lt, ms) }
                    }
                    _ => return Err(invalid(format!("a time is compared by within, after or before, not {op}"))),
                };
                Ok(Some(Node::Leaf(Leaf::Modified { cmp, value: bound })))
            }
            "under" => {
                if said.is_empty() {
                    return Ok(None);
                }
                self.is_folder_read = true;
                let shown = crate::tree::root_normal(&said, self.sep);
                let lower = lower_of(shown.trim_end_matches(self.sep));
                Ok(Some(Node::Leaf(Leaf::Under { lower, is_deep: value["isDeep"].as_bool().unwrap_or(true) })))
            }
            "" => Ok(None),
            _ => Err(invalid(format!("a condition on {field} is not known"))),
        }
    }

    pub fn is_match(&self, item: &Item) -> bool {
        match &self.node {
            None => true,
            Some(node) => self.node_holds(node, item),
        }
    }

    fn node_holds(&self, node: &Node, item: &Item) -> bool {
        match node {
            Node::All(list) => list.iter().all(|one| self.node_holds(one, item)),
            Node::Any(list) => list.iter().any(|one| self.node_holds(one, item)),
            Node::Not(one) => !self.node_holds(one, item),
            Node::Leaf(leaf) => self.leaf_holds(leaf, item),
        }
    }

    fn leaf_holds(&self, leaf: &Leaf, item: &Item) -> bool {
        match leaf {
            Leaf::Text { field, test } => self.text_holds(*field, test, item),
            Leaf::Kind { is_dir } => item.entry.is_dir() == *is_dir,
            Leaf::Ext { list } => {
                if item.entry.is_dir() {
                    return false;
                }
                match item.lower.rfind('.') {
                    Some(at) if at > 0 => list.iter().any(|one| one == &item.lower[at + 1..]),
                    _ => false,
                }
            }
            Leaf::Size { cmp, value } => !item.entry.is_dir() && item.entry.flags & crate::tree::FLAG_STAT != 0 && cmp.holds(item.entry.size, *value),
            Leaf::Modified { cmp, value } => item.entry.mtime != 0 && cmp.holds(item.entry.mtime, *value),
            Leaf::Under { lower, is_deep } => {
                let folder = item.folder_lower.trim_end_matches(self.sep);
                if *is_deep {
                    folder == lower || (folder.len() > lower.len() && folder.starts_with(lower.as_str()) && folder[lower.len()..].starts_with(self.sep))
                } else {
                    folder == lower
                }
            }
        }
    }

    fn text_holds(&self, field: Field, test: &Test, item: &Item) -> bool {
        match test {
            Test::Contains { finder, is_case, has_sep } => {
                let (name, folder) = if *is_case { (item.name, item.folder) } else { (item.lower, item.folder_lower) };
                match field {
                    Field::Name => finder.find(name.as_bytes()).is_some(),
                    Field::Folder => finder.find(folder.as_bytes()).is_some(),
                    Field::Path => {
                        if *has_sep {
                            finder.find(path_make(folder, name, self.sep).as_bytes()).is_some()
                        } else {
                            finder.find(name.as_bytes()).is_some() || finder.find(folder.as_bytes()).is_some()
                        }
                    }
                }
            }
            Test::Regex(regex) => match field {
                Field::Name => regex.is_match(item.name),
                Field::Folder => regex.is_match(item.folder),
                Field::Path => regex.is_match(&path_make(item.folder, item.name, self.sep)),
            },
        }
    }

    /// where the words matched in a row: in its name and in its folder, as ranges of UTF-16 units
    /// (what the page counts in)
    pub fn marks(&self, name: &str, folder: &str) -> (Vec<[usize; 2]>, Vec<[usize; 2]>) {
        let mut name_list = Vec::new();
        let mut folder_list = Vec::new();
        for mark in &self.mark_list {
            match mark.field {
                Field::Name => name_list.extend(mark.regex.find_iter(name).filter(|one| !one.is_empty()).map(|one| (one.start(), one.end()))),
                Field::Folder => folder_list.extend(mark.regex.find_iter(folder).filter(|one| !one.is_empty()).map(|one| (one.start(), one.end()))),
                Field::Path => {
                    let path = path_make(folder, name, self.sep);
                    let name_start = path.len() - name.len();
                    for found in mark.regex.find_iter(&path).filter(|one| !one.is_empty()) {
                        if found.start() < folder.len() {
                            folder_list.push((found.start(), found.end().min(folder.len())));
                        }
                        if found.end() > name_start {
                            name_list.push((found.start().max(name_start) - name_start, found.end() - name_start));
                        }
                    }
                }
            }
        }
        (utf16_ranges(name, name_list), utf16_ranges(folder, folder_list))
    }
}

pub fn path_make(folder: &str, name: &str, sep: char) -> String {
    crate::tree::path_join(folder, name, sep)
}

fn utf16_ranges(text: &str, mut list: Vec<(usize, usize)>) -> Vec<[usize; 2]> {
    if list.is_empty() {
        return Vec::new();
    }
    list.sort();
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for (start, end) in list {
        match merged.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => merged.push((start, end)),
        }
    }
    let unit_at = |byte: usize| text[..text.floor_char_boundary(byte)].encode_utf16().count();
    merged.into_iter().map(|(start, end)| [unit_at(start), unit_at(end)]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::{FLAG_DIR, FLAG_STAT};

    fn entry(is_dir: bool, size: u64) -> Entry {
        let mut tree = crate::tree::Tree::new("/", '/');
        let index = tree.add(0, "x", if is_dir { FLAG_DIR } else { FLAG_STAT }, size, 1_700_000_000_000);
        *tree.entry(index)
    }

    fn holds(query: &Query, name: &str, folder: &str, is_dir: bool) -> bool {
        let compiled = Compiled::new(query, '\\').unwrap();
        let entry = entry(is_dir, 2048);
        compiled.is_match(&Item { name, lower: &lower_of(name), folder, folder_lower: &lower_of(folder), entry: &entry })
    }

    fn text(text: &str) -> Query {
        Query { text: text.into(), ..Query::default() }
    }

    #[test]
    fn words_are_and_in_any_order() {
        assert!(holds(&text("report 2026"), "2026 Annual Report.pdf", "Z:\\docs", false));
        assert!(holds(&text("REPORT annual"), "2026 Annual Report.pdf", "Z:\\docs", false));
        assert!(!holds(&text("report 2025"), "2026 Annual Report.pdf", "Z:\\docs", false));
    }

    #[test]
    fn quotes_or_not_wildcards() {
        assert!(holds(&text("\"annual report\""), "2026 Annual Report.pdf", "Z:\\", false));
        assert!(!holds(&text("\"report annual\""), "2026 Annual Report.pdf", "Z:\\", false));
        assert!(holds(&text("jpg|pdf"), "a.pdf", "Z:\\", false));
        assert!(holds(&text("jpg | pdf"), "a.pdf", "Z:\\", false));
        assert!(!holds(&text("a !pdf"), "a.pdf", "Z:\\", false));
        assert!(holds(&text("*.pdf"), "a.pdf", "Z:\\", false));
        assert!(!holds(&text("*.pd"), "a.pdf", "Z:\\", false));
        assert!(holds(&text("a?pdf"), "a.pdf", "Z:\\", false));
    }

    #[test]
    fn a_separator_reads_the_path() {
        assert!(holds(&text("docs/a"), "a.pdf", "Z:\\docs", false));
        assert!(holds(&text("docs\\a.pdf"), "a.pdf", "Z:\\docs", false));
        assert!(!holds(&text("docs/b"), "a.pdf", "Z:\\docs", false));
        let path = Query { text: "docs pdf".into(), target: "path".into(), ..Query::default() };
        assert!(holds(&path, "a.pdf", "Z:\\docs", false));
        assert!(!holds(&text("docs pdf"), "a.pdf", "Z:\\docs", false));
    }

    #[test]
    fn kinds_and_functions() {
        let folder = Query { text: "photos".into(), kind: "folder".into(), ..Query::default() };
        assert!(holds(&folder, "Photos", "Z:\\", true));
        assert!(!holds(&folder, "photos.txt", "Z:\\", false));
        assert!(holds(&text("ext:pdf;docx"), "a.DOCX", "Z:\\", false));
        assert!(!holds(&text("ext:pdf"), "pdf", "Z:\\", false));
        assert!(holds(&text("file:"), "a", "Z:\\", false));
        assert!(!holds(&text("folder:"), "a", "Z:\\", false));
        assert!(holds(&text("C:\\docs"), "docs", "C:\\", true), "a drive's letter is no kind of word");
    }

    #[test]
    fn regular_expressions() {
        let regex = Query { text: "^IMG_\\d{4}\\.jpe?g$".into(), is_regex: true, ..Query::default() };
        let path_regex = Query { text: "photos/20\\d\\d/".into(), is_regex: true, ..Query::default() };
        assert!(holds(&path_regex, "a.jpg", "Z:\\Photos\\2026", false), "a / in a regular expression reads the path, as its separator");
        assert!(!holds(&path_regex, "a.jpg", "Z:\\Photos\\x2026", false));
        assert!(holds(&regex, "img_2026.jpeg", "Z:\\", false));
        assert!(!holds(&regex, "img_26.jpeg", "Z:\\", false));
        let case = Query { is_case: true, ..regex.clone() };
        assert!(!holds(&case, "img_2026.jpeg", "Z:\\", false));
        assert!(holds(&text("regex:^a.c$"), "abc", "Z:\\", false));
        assert!(Compiled::new(&Query { text: "a(".into(), is_regex: true, ..Query::default() }, '\\').is_err());
    }

    #[test]
    fn conditions_of_the_panel() {
        let expr = serde_json::json!({ "op": "and", "itemList": [
            { "field": "ext", "value": "pdf" },
            { "op": "not", "itemList": [{ "field": "name", "op": "startsWith", "value": "draft" }] },
            { "field": "size", "op": ">", "amount": 1, "unit": "KB" },
            { "field": "under", "value": "z:/docs", "isDeep": true },
        ] });
        let query = Query { expr: Some(expr), ..Query::default() };
        assert!(holds(&query, "final.pdf", "Z:\\docs\\2026", false));
        assert!(!holds(&query, "draft final.pdf", "Z:\\docs", false));
        assert!(!holds(&query, "final.pdf", "Z:\\docs2", false));
        let shallow = Query { expr: Some(serde_json::json!({ "field": "under", "value": "Z:\\docs", "isDeep": false })), ..Query::default() };
        assert!(!holds(&shallow, "a.pdf", "Z:\\docs\\2026", false));
        assert!(holds(&shallow, "a.pdf", "Z:\\docs", false));
    }

    #[test]
    fn marks_are_where_it_matched() {
        let compiled = Compiled::new(&text("rep 2026"), '\\').unwrap();
        let (name, folder) = compiled.marks("2026 Annual Report.pdf", "Z:\\docs");
        assert_eq!(name, vec![[0, 4], [12, 15]]);
        assert!(folder.is_empty());
        let compiled = Compiled::new(&text("docs/a"), '\\').unwrap();
        let (name, folder) = compiled.marks("a.pdf", "Z:\\docs");
        assert_eq!(folder, vec![[3, 7]]);
        assert_eq!(name, vec![[0, 1]]);
        // a name in other letters is counted as the page counts it
        let compiled = Compiled::new(&text("报告"), '\\').unwrap();
        assert_eq!(compiled.marks("年度报告.pdf", "").0, vec![[2, 4]]);
        // what is negated is not marked
        let compiled = Compiled::new(&text("a !b"), '\\').unwrap();
        assert_eq!(compiled.marks("ab", "").0, vec![[0, 1]]);
    }
}
