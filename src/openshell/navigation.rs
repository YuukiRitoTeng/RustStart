//! Keyboard selection rules derived from MenuContainer::OnKeyDown and
//! ProgramsTree::OnKeyDown. Rows are already filtered to selectable items;
//! GPUI supplies their visual column, retained focus and invoke action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction { Up, Down, First, Last, Left, Right }

/// The menu keeps a logical column even if a narrow viewport scrolls. The
/// source wraps vertical selection and restricts Home/End to the active
/// column; moving horizontally uses the corresponding row in the other one.
pub fn select(columns: &[usize], current: Option<usize>, direction: Direction) -> Option<usize> {
    if columns.is_empty() { return None; }
    let Some(index) = current.filter(|i| *i < columns.len()) else {
        return Some(if matches!(direction, Direction::Up | Direction::Last) { columns.len()-1 } else { 0 });
    };
    let column = columns[index];
    let rows = columns.iter().enumerate().filter_map(|(i,c)| (*c == column).then_some(i)).collect::<Vec<_>>();
    let position = rows.iter().position(|i| *i==index)?;
    match direction {
        Direction::Up => Some(rows[(position+rows.len()-1)%rows.len()]),
        Direction::Down => Some(rows[(position+1)%rows.len()]),
        Direction::First => rows.first().copied(),
        Direction::Last => rows.last().copied(),
        Direction::Left | Direction::Right => {
            let next = if direction==Direction::Left {
                columns.iter().copied().filter(|c|*c<column).max()
            } else {
                columns.iter().copied().filter(|c|*c>column).min()
            }?;
            let rows = columns.iter().enumerate().filter_map(|(i,c)| (*c==next).then_some(i)).collect::<Vec<_>>();
            rows.get(position.min(rows.len()-1)).copied()
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn wraps_and_skips_other_columns() {
        let columns=[0,0,0,1,1];
        assert_eq!(select(&columns,None,Direction::Down),Some(0));
        assert_eq!(select(&columns,None,Direction::Up),Some(4));
        assert_eq!(select(&columns,Some(2),Direction::Down),Some(0));
        assert_eq!(select(&columns,Some(3),Direction::Up),Some(4));
        assert_eq!(select(&columns,Some(4),Direction::First),Some(3));
        assert_eq!(select(&columns,Some(3),Direction::Last),Some(4));
        assert_eq!(select(&columns,Some(2),Direction::Right),Some(4));
        assert_eq!(select(&columns,Some(4),Direction::Left),Some(1));
        assert_eq!(select(&columns,Some(0),Direction::Left),None);
        assert_eq!(select(&[],None,Direction::Down),None);
    }
}

/// Source MenuContainer::UpdateAccelerators/OnChar: explicit ampersand
/// mnemonic wins when unique; otherwise cycle through matching rows.
pub fn mnemonic(label: &str) -> Option<(char, bool)> {
    let mut chars = label.chars().peekable();
    let first = chars.peek().copied()?;
    while let Some(c) = chars.next() {
        if c == '&' {
            match chars.next() {
                Some('&') => continue,
                Some(c) => return Some((c.to_uppercase().next()?, true)),
                None => break,
            }
        }
    }
    Some((first.to_uppercase().next()?, false))
}
pub fn display_label(label: &str) -> String {
    let mut result = String::new();
    let mut chars = label.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '&' && chars.peek().is_some() {
            if chars.peek() == Some(&'&') { chars.next(); result.push('&'); }
        } else { result.push(c); }
    }
    result
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MnemonicAction { Select(usize), Activate(usize) }
pub fn select_mnemonic(labels: &[Option<&str>], current: Option<usize>, key: char) -> Option<MnemonicAction> {
    let key = key.to_uppercase().next()?;
    let n = labels.len();
    if n == 0 { return None; }
    let start = current.filter(|i| *i < n).map_or(0, |i| (i+1)%n);
    let matches:Vec<_> = (0..n).map(|i| (start+i)%n).filter_map(|i| {
        let (c, explicit) = mnemonic(labels[i]?)?;
        (c == key).then_some((i, explicit))
    }).collect();
    let first = matches.first()?.0;
    let explicit:Vec<_> = matches.iter().filter(|(_,e)| *e).collect();
    if explicit.len() == 1 { Some(MnemonicAction::Activate(explicit[0].0)) }
    else if matches.len() > 1 { Some(MnemonicAction::Select(first)) }
    else { Some(MnemonicAction::Activate(first)) }
}
#[cfg(test)]
mod mnemonic_tests {
    use super::*;
    #[test]
    fn explicit_wins_and_ambiguous_cycles() {
        assert_eq!(mnemonic("Save && E&xit"), Some(('X',true)));
        assert_eq!(display_label("Save && E&xit"), "Save & Exit");
        assert_eq!(select_mnemonic(&[Some("Alpha"),Some("&About"),Some("Access")],None,'a'),Some(MnemonicAction::Activate(1)));
        assert_eq!(select_mnemonic(&[Some("Alpha"),None,Some("Access")],Some(0),'a'),Some(MnemonicAction::Select(2)));
        assert_eq!(select_mnemonic(&[Some("Alpha"),None,Some("Access")],Some(2),'a'),Some(MnemonicAction::Select(0)));
        assert_eq!(select_mnemonic(&[Some("设置")],None,'设'),Some(MnemonicAction::Activate(0)));
        assert_eq!(select_mnemonic(&[],None,'a'),None);
    }
}
