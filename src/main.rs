#![expect(incomplete_features)]
#![feature(explicit_tail_calls)]
#![feature(rust_preserve_none_cc)]

pub mod bytecode;
pub mod compiler;
pub mod disasm;
pub mod vm;

use std::{env, fs, process};

fn main() {
    let args: Vec<String> = env::args().collect();

    let source = match args.len() {
        2 => fs::read_to_string(&args[1]).unwrap_or_else(|e| {
            eprintln!("error: cannot read `{}`: {e}", args[1]);
            process::exit(1);
        }),
        3 if args[1] == "-e" => args[2].clone(),
        _ => {
            eprintln!("usage: vms <file>");
            eprintln!("       vms -e \"<program>\"");
            process::exit(1);
        }
    };

    let code = match compiler::compile(&source) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("{e}");
            process::exit(1);
        }
    };

    eprintln!("{}", disasm::disassemble(&code));

    match vm::execute(&code) {
        Ok(val) => println!("{val}"),
        Err(e) => {
            eprintln!("runtime error: {e:?}");
            process::exit(1);
        }
    }
}
