#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    Modified,
    Added,
    Deleted,
    Renamed,
    Untracked,
    Conflicted,
}

impl ChangeKind {
    pub fn letter(self) -> &'static str {
        match self {
            Self::Modified => "M",
            Self::Added => "A",
            Self::Deleted => "D",
            Self::Renamed => "R",
            Self::Untracked => "U",
            Self::Conflicted => "!",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileChange {
    /// Path relative to the repository, with forward slashes.
    pub path: String,
    pub kind: ChangeKind,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GitStatus {
    pub branch: Option<String>,
    pub upstream: Option<String>,
    pub ahead: usize,
    pub behind: usize,
    pub staged: Vec<FileChange>,
    pub unstaged: Vec<FileChange>,
}

impl GitStatus {
    pub fn change_count(&self) -> usize {
        self.staged.len() + self.unstaged.len()
    }

    /// Parses `git status --porcelain=v2 --branch -z`.
    pub fn parse(output: &str) -> Self {
        let mut status = Self::default();
        let mut records = output.split('\0').filter(|record| !record.is_empty());
        while let Some(record) = records.next() {
            let (tag, rest) = record.split_once(' ').unwrap_or((record, ""));
            match tag {
                "#" => status.parse_header(rest),
                "1" => status.add_tracked(rest, 7),
                "2" => {
                    status.add_tracked(rest, 8);
                    // Renames carry the old path in a record of its own.
                    records.next();
                }
                "u" => {
                    if let Some(path) = rest.splitn(10, ' ').nth(9) {
                        status.unstaged.push(FileChange {
                            path: path.to_owned(),
                            kind: ChangeKind::Conflicted,
                        });
                    }
                }
                "?" => status.unstaged.push(FileChange {
                    path: rest.to_owned(),
                    kind: ChangeKind::Untracked,
                }),
                _ => {}
            }
        }
        status.staged.sort_by(|first, second| first.path.cmp(&second.path));
        status.unstaged.sort_by(|first, second| first.path.cmp(&second.path));
        status
    }

    fn parse_header(&mut self, header: &str) {
        let (key, value) = header.split_once(' ').unwrap_or((header, ""));
        match key {
            "branch.head" => self.branch = Some(value.to_owned()),
            "branch.upstream" => self.upstream = Some(value.to_owned()),
            "branch.ab" => {
                let mut counts = value
                    .split(' ')
                    .map(|count| count[1..].parse().unwrap_or(0));
                self.ahead = counts.next().unwrap_or(0);
                self.behind = counts.next().unwrap_or(0);
            }
            _ => {}
        }
    }

    fn add_tracked(&mut self, record: &str, fields_before_path: usize) {
        let mut fields = record.splitn(fields_before_path + 1, ' ');
        let (Some(states), Some(path)) = (fields.next(), fields.nth(fields_before_path - 1)) else {
            return;
        };
        let mut states = states.chars();
        for list in [&mut self.staged, &mut self.unstaged] {
            if let Some(kind) = states.next().and_then(change_kind) {
                list.push(FileChange {
                    path: path.to_owned(),
                    kind,
                });
            }
        }
    }
}

fn change_kind(state: char) -> Option<ChangeKind> {
    Some(match state {
        'M' | 'T' => ChangeKind::Modified,
        'A' => ChangeKind::Added,
        'D' => ChangeKind::Deleted,
        'R' | 'C' => ChangeKind::Renamed,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(path: &str, kind: ChangeKind) -> FileChange {
        FileChange {
            path: path.to_owned(),
            kind,
        }
    }

    #[test]
    fn porcelain_output_is_parsed() {
        let output = "# branch.oid abc\0# branch.head main\0# branch.upstream origin/main\0\
            # branch.ab +2 -1\0\
            1 MM N... 100644 100644 100644 aaa bbb src/my file.rs\0\
            2 R. N... 100644 100644 100644 aaa bbb R100 new.rs\0old.rs\0\
            u UU N... 100644 100644 100644 100644 a b c both.rs\0\
            ? notes.txt\0";
        assert_eq!(
            GitStatus::parse(output),
            GitStatus {
                branch: Some("main".to_owned()),
                upstream: Some("origin/main".to_owned()),
                ahead: 2,
                behind: 1,
                staged: vec![
                    change("new.rs", ChangeKind::Renamed),
                    change("src/my file.rs", ChangeKind::Modified)
                ],
                unstaged: vec![
                    change("both.rs", ChangeKind::Conflicted),
                    change("notes.txt", ChangeKind::Untracked),
                    change("src/my file.rs", ChangeKind::Modified)
                ],
            }
        );
    }
}
