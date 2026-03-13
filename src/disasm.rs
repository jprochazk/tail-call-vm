use std::fmt;

use crate::bytecode::*;

pub struct Insn(pub Instruction);

impl fmt::Display for Insn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let insn = self.0;
        match opcode(insn) {
            OP_NOP => write!(f, "nop"),
            OP_ADD => {
                let (a, b, c) = (field_a(insn), field_b(insn), field_c(insn));
                write!(f, "add      r{a}, r{b}, r{c}")
            }
            OP_SUB => {
                let (a, b, c) = (field_a(insn), field_b(insn), field_c(insn));
                write!(f, "sub      r{a}, r{b}, r{c}")
            }
            OP_LOAD_INT => {
                let (a, sbx) = (field_a(insn), field_sbx(insn));
                write!(f, "load_int r{a}, {sbx}")
            }
            OP_MOV => {
                let (a, b) = (field_a(insn), field_b(insn));
                write!(f, "mov      r{a}, r{b}")
            }
            OP_STOP => write!(f, "stop"),
            op => write!(f, "<unknown opcode {op:#04x}>"),
        }
    }
}

impl fmt::Debug for Insn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

pub fn disassemble(code: &[Instruction]) -> String {
    let mut out = String::new();
    let w = num_digits(code.len());
    for (i, &insn) in code.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(&format!("{i:w$}  {}", Insn(insn)));
    }
    out
}

fn num_digits(v: usize) -> usize {
    if v == 0 {
        return 1;
    }
    v.ilog10() as usize + 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bytecode;

    #[test]
    fn disassemble_program() {
        let code = [
            bytecode::load_int(1, 10),
            bytecode::load_int(2, -5),
            bytecode::add(0, 1, 2),
            bytecode::mov(3, 0),
            bytecode::nop(),
            bytecode::stop(),
        ];
        insta::assert_snapshot!(disassemble(&code));
    }

    #[test]
    fn unknown_opcode() {
        insta::assert_snapshot!(disassemble(&[0xFF]));
    }
}
