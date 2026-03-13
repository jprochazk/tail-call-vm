use crate::bytecode::{
    Instruction, OP_ADD, OP_LOAD_INT, OP_MOV, OP_NOP, OP_STOP, OP_SUB, field_a, field_b, field_c,
    field_sbx, opcode,
};

pub type Value = i64;

pub struct Stack {
    registers: [Value; 256],
}

impl Stack {
    pub fn new() -> Self {
        Self {
            registers: [0; 256],
        }
    }

    #[inline(always)]
    pub fn get(&self, reg: u8) -> Value {
        unsafe { *self.registers.get_unchecked(reg as usize) }
    }

    #[inline(always)]
    pub fn set(&mut self, reg: u8, val: Value) {
        unsafe {
            *self.registers.get_unchecked_mut(reg as usize) = val;
        }
    }
}

pub struct Vm {}

impl Vm {
    pub fn new() -> Self {
        Self {}
    }
}

#[derive(Clone, Copy)]
pub struct UnsafeIp(*const Instruction);

impl UnsafeIp {
    pub fn new(code: &[Instruction]) -> Self {
        Self(code.as_ptr())
    }

    #[inline(always)]
    pub unsafe fn next(self) -> (Instruction, UnsafeIp) {
        let insn = unsafe { *self.0 };
        (insn, UnsafeIp(unsafe { self.0.add(1) }))
    }
}

pub type Result = std::result::Result<Value, VmError>;

#[derive(Debug)]
pub enum VmError {
    UnknownOpcode(u8),
}

type Handler = extern "rust-preserve-none" fn(&mut Vm, UnsafeIp, Instruction, &mut Stack) -> Result;

static JUMP_TABLE: [Handler; 256] = const {
    let mut table = [op_trap as Handler; 256];
    table[OP_NOP as usize] = op_nop;
    table[OP_ADD as usize] = op_add;
    table[OP_SUB as usize] = op_sub;
    table[OP_LOAD_INT as usize] = op_load_int;
    table[OP_MOV as usize] = op_mov;
    table[OP_STOP as usize] = op_stop;
    table
};

// Macro (not fn) so `become` is always at the tail position of the caller.
macro_rules! dispatch {
    ($vm:expr, $ip:expr, $sp:expr) => {{
        let (insn, ip) = unsafe { $ip.next() };
        let handler = JUMP_TABLE[opcode(insn) as usize];
        become handler($vm, ip, insn, $sp)
    }};
}

#[inline(always)]
unsafe fn dispatch_first(vm: &mut Vm, ip: UnsafeIp, sp: &mut Stack) -> Result {
    let (insn, ip) = unsafe { ip.next() };
    let handler = JUMP_TABLE[opcode(insn) as usize];
    handler(vm, ip, insn, sp)
}

extern "rust-preserve-none" fn op_trap(
    _vm: &mut Vm,
    _ip: UnsafeIp,
    insn: Instruction,
    _sp: &mut Stack,
) -> Result {
    Err(VmError::UnknownOpcode(opcode(insn)))
}

extern "rust-preserve-none" fn op_nop(
    vm: &mut Vm,
    ip: UnsafeIp,
    _insn: Instruction,
    sp: &mut Stack,
) -> Result {
    dispatch!(vm, ip, sp)
}

extern "rust-preserve-none" fn op_add(
    vm: &mut Vm,
    ip: UnsafeIp,
    insn: Instruction,
    sp: &mut Stack,
) -> Result {
    let (a, b, c) = (field_a(insn), field_b(insn), field_c(insn));
    sp.set(a, sp.get(b).wrapping_add(sp.get(c)));
    dispatch!(vm, ip, sp)
}

extern "rust-preserve-none" fn op_sub(
    vm: &mut Vm,
    ip: UnsafeIp,
    insn: Instruction,
    sp: &mut Stack,
) -> Result {
    let (a, b, c) = (field_a(insn), field_b(insn), field_c(insn));
    sp.set(a, sp.get(b).wrapping_sub(sp.get(c)));
    dispatch!(vm, ip, sp)
}

extern "rust-preserve-none" fn op_load_int(
    vm: &mut Vm,
    ip: UnsafeIp,
    insn: Instruction,
    sp: &mut Stack,
) -> Result {
    sp.set(field_a(insn), field_sbx(insn) as Value);
    dispatch!(vm, ip, sp)
}

extern "rust-preserve-none" fn op_mov(
    vm: &mut Vm,
    ip: UnsafeIp,
    insn: Instruction,
    sp: &mut Stack,
) -> Result {
    sp.set(field_a(insn), sp.get(field_b(insn)));
    dispatch!(vm, ip, sp)
}

extern "rust-preserve-none" fn op_stop(
    _vm: &mut Vm,
    _ip: UnsafeIp,
    _insn: Instruction,
    sp: &mut Stack,
) -> Result {
    Ok(sp.get(0))
}

pub fn execute(code: &[Instruction]) -> Result {
    let mut vm = Vm::new();
    let mut stack = Stack::new();
    let ip = UnsafeIp::new(code);
    unsafe { dispatch_first(&mut vm, ip, &mut stack) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bytecode;

    #[test]
    fn just_stop() {
        let code = [bytecode::stop()];
        assert_eq!(execute(&code).unwrap(), 0);
    }

    #[test]
    fn load_and_stop() {
        let code = [bytecode::load_int(0, 42), bytecode::stop()];
        assert_eq!(execute(&code).unwrap(), 42);
    }

    #[test]
    fn add_two_values() {
        let code = [
            bytecode::load_int(1, 10),
            bytecode::load_int(2, 32),
            bytecode::add(0, 1, 2),
            bytecode::stop(),
        ];
        assert_eq!(execute(&code).unwrap(), 42);
    }

    #[test]
    fn sub_two_values() {
        let code = [
            bytecode::load_int(1, 50),
            bytecode::load_int(2, 8),
            bytecode::sub(0, 1, 2),
            bytecode::stop(),
        ];
        assert_eq!(execute(&code).unwrap(), 42);
    }

    #[test]
    fn mov_register() {
        let code = [
            bytecode::load_int(5, 99),
            bytecode::mov(0, 5),
            bytecode::stop(),
        ];
        assert_eq!(execute(&code).unwrap(), 99);
    }

    #[test]
    fn nop_is_transparent() {
        let code = [
            bytecode::load_int(0, 7),
            bytecode::nop(),
            bytecode::nop(),
            bytecode::nop(),
            bytecode::stop(),
        ];
        assert_eq!(execute(&code).unwrap(), 7);
    }

    #[test]
    fn invalid_opcode_traps() {
        let code = [0xFF_u32];
        let err = execute(&code).unwrap_err();
        match err {
            VmError::UnknownOpcode(op) => assert_eq!(op, 0xFF),
        }
    }

    #[test]
    fn negative_load() {
        let code = [
            bytecode::load_int(1, -10),
            bytecode::load_int(2, 3),
            bytecode::add(0, 1, 2),
            bytecode::stop(),
        ];
        assert_eq!(execute(&code).unwrap(), -7);
    }
}
