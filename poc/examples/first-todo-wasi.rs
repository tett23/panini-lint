use std::io::{self, Read};

fn main() -> io::Result<()> {
    let mut input = String::new();
    io::stdin().read_to_string(&mut input)?;

    if let Some((start, end)) = input.lines().find_map(todo_range) {
        println!(
            r#"{{"kind":"diag","code":"todo","severity":"warning","start":{start},"end":{end},"message":"TODO が残っています"}}"#
        );
    }

    Ok(())
}

fn todo_range(line: &str) -> Option<(u32, u32)> {
    // Match the field order of panini's token records.
    let token = line.strip_prefix(r#"{"kind":"token","sentence_id":"#)?;
    let (_, fields) = token.split_once(r#","range":["#)?;
    let (range, surface) = fields.split_once(r#"],"surface":""#)?;
    if !surface.starts_with(r#"TODO","#) {
        return None;
    }
    let (start, end) = range.split_once(',')?;
    Some((start.parse().ok()?, end.parse().ok()?))
}
