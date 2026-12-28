//! Creates the solver's tables in the given folder, to be shipped with the program.

use std::path::PathBuf;

fn main() -> std::io::Result<()> {
    let folder = std::env::args_os().nth(1).map(PathBuf::from).expect("usage: tables <folder>");
    twist_solver::Solver::load(&folder).map(drop)
}
