//! Stage only new, user-selected originals. Never reorder existing source indices.
use super::{Doc, Res, Task};
use std::collections::HashSet;

#[cfg(test)]
pub fn stage(task: &Task, incoming: Vec<Doc>) -> Res<Vec<Doc>> {
    if !task.docs.iter().any(|d| d.done) || task.docs.iter().any(|d| d.selected && !d.done) {
        return Err("请先完成当前文件识别".into());
    }
    Ok(mark_duplicates(task, incoming))
}

/// Projects permit a first import into an empty month and further imports
/// while recognition is paused. Duplicate handling is the same in every case.
pub fn mark_duplicates(task: &Task, mut incoming: Vec<Doc>) -> Vec<Doc> {
    let mut seen: HashSet<String> = task
        .docs
        .iter()
        .filter(|d| d.selected)
        .map(|d| d.hash.clone())
        .collect();
    for doc in &mut incoming {
        if !doc.selected {
            continue;
        }
        if doc.hash.is_empty() || !seen.insert(doc.hash.clone()) {
            doc.selected = false;
            if doc.error.is_empty() {
                doc.error = "文件内容重复，已跳过".into();
            }
        }
    }
    incoming
}

pub fn prepare(staged: &[Doc], choices: Vec<Doc>) -> Res<Vec<Doc>> {
    if staged.len() != choices.len() {
        return Err("请重新选择单据".into());
    }
    let mut accepted = Vec::new();
    for (source, choice) in staged.iter().zip(choices) {
        if !choice.selected {
            continue;
        }
        if !source.selected || source.path != choice.path || source.hash != choice.hash {
            return Err("文件重复或与所选原件不符，请重新选择".into());
        }
        if choice.company.trim().is_empty() || !matches!(choice.kind.as_str(), "bank" | "form") {
            return Err("请填写子公司并指定单据类型".into());
        }
        accepted.push(Doc {
            company: choice.company.trim().into(),
            kind: choice.kind,
            ..source.clone()
        });
    }
    if accepted.is_empty() {
        return Err("请选择至少一份新单据".into());
    }
    Ok(accepted)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn doc(hash: &str) -> Doc {
        Doc {
            path: format!("{hash}.pdf"),
            hash: hash.into(),
            kind: "bank".into(),
            selected: true,
            company: "公司".into(),
            ..Doc::default()
        }
    }

    #[test]
    fn skip_duplicates_and_preserve_only_permitted_edits() {
        let mut t = Task {
            docs: vec![doc("a")],
            ..Task::default()
        };
        assert!(stage(&t, vec![doc("b")]).is_err());
        t.docs[0].done = true;
        let staged = stage(&t, vec![doc("a"), doc("b"), doc("b")]).unwrap();
        assert!(!staged[0].selected && staged[1].selected && !staged[2].selected);
        let mut choices = staged.clone();
        choices[1].kind = "form".into();
        choices[1].company = "  子公司 ".into();
        choices[1].done = true;
        let added = prepare(&staged, choices.clone()).unwrap();
        assert_eq!(added.len(), 1);
        assert_eq!(added[0].company, "子公司");
        assert_eq!(added[0].kind, "form");
        assert!(!added[0].done);
        choices[0].selected = true;
        assert!(prepare(&staged, choices.clone()).is_err());
        choices[0].selected = false;
        choices[1].path = "different.pdf".into();
        assert!(prepare(&staged, choices).is_err());
        assert_eq!(t.docs.len(), 1);
    }
}
