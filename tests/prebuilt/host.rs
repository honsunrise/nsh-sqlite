use std::env;

fn main() -> Result<(), String> {
    let libraries = env::args().nth(1).ok_or("missing library description")?;
    let entry = env::args().nth(2).ok_or("missing TSX entry")?;
    let sets = nsh_dev::prebuilt::load(&libraries)?;
    for _ in 0..2 {
        let mut app = nsh_testing::tsx(&entry, sets.clone())?;
        app.wait_for("text:SQLite passed")?;
    }
    Ok(())
}
