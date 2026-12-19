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
