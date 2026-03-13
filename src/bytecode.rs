// 32-bit fixed-width bytecode encoding.
//
// Instruction word layout (bit 0 = LSB):
//
//  31           24 23            16 15             8 7              0
// +--------------+-+--------------+-+--------------+-+--------------+
// |              |                |                |    opcode      |
// +--------------+-+--------------+-+--------------+-+--------------+
//
// | Format | Bits 8..16 | Bits 16..24 | Bits 24..32 |
// |--------|------------|-------------|-------------|
// | 8-8-8  | A (u8)     | B (u8)      | C (u8)      |
// | 8-16   | A (u8)     | Bx (u16)    |             |
// | 8-16s  | A (u8)     | sBx (i16)   |             |
// | 24     | Ax (u24)   |             |             |
// | 24s    | sAx (i24)  |             |             |

pub type Instruction = u32;

pub const OP_NOP: u8 = 0;
pub const OP_ADD: u8 = 1; // 8-8-8: rA = rB + rC
pub const OP_SUB: u8 = 2; // 8-8-8: rA = rB - rC
pub const OP_LOAD_INT: u8 = 3; // 8-16s: rA = sBx
pub const OP_MOV: u8 = 4; // 8-8-8: rA = rB
pub const OP_STOP: u8 = 5; // halt, returns r0

// Field extraction

#[inline(always)]
pub const fn opcode(insn: Instruction) -> u8 {
    (insn & 0xFF) as u8
}

#[inline(always)]
pub const fn field_a(insn: Instruction) -> u8 {
    ((insn >> 8) & 0xFF) as u8
}

#[inline(always)]
pub const fn field_b(insn: Instruction) -> u8 {
    ((insn >> 16) & 0xFF) as u8
}

#[inline(always)]
pub const fn field_c(insn: Instruction) -> u8 {
    ((insn >> 24) & 0xFF) as u8
}

#[inline(always)]
pub const fn field_bx(insn: Instruction) -> u16 {
    ((insn >> 16) & 0xFFFF) as u16
}

#[inline(always)]
pub const fn field_sbx(insn: Instruction) -> i16 {
    field_bx(insn) as i16
}

#[inline(always)]
pub const fn field_ax(insn: Instruction) -> u32 {
    insn >> 8
}

/// Sign-extends 24 bits to i32.
#[inline(always)]
pub const fn field_sax(insn: Instruction) -> i32 {
    ((insn as i32) << 0) >> 8
}

// Encoding

#[inline(always)]
pub const fn encode_abc(op: u8, a: u8, b: u8, c: u8) -> Instruction {
    (op as u32) | ((a as u32) << 8) | ((b as u32) << 16) | ((c as u32) << 24)
}

#[inline(always)]
pub const fn encode_abx(op: u8, a: u8, bx: u16) -> Instruction {
    (op as u32) | ((a as u32) << 8) | ((bx as u32) << 16)
}

#[inline(always)]
pub const fn encode_asbx(op: u8, a: u8, sbx: i16) -> Instruction {
    encode_abx(op, a, sbx as u16)
}

#[inline(always)]
pub const fn encode_ax(op: u8, ax: u32) -> Instruction {
    debug_assert!(ax < (1 << 24), "Ax operand exceeds 24 bits");
    (op as u32) | (ax << 8)
}

#[inline(always)]
pub const fn encode_sax(op: u8, sax: i32) -> Instruction {
    debug_assert!(
        sax >= -(1 << 23) && sax < (1 << 23),
        "sAx out of 24-bit signed range"
    );
    (op as u32) | (((sax as u32) & 0x00FF_FFFF) << 8)
}

// Instruction constructors

#[inline(always)]
pub const fn nop() -> Instruction {
    encode_ax(OP_NOP, 0)
}

#[inline(always)]
pub const fn add(dst: u8, lhs: u8, rhs: u8) -> Instruction {
    encode_abc(OP_ADD, dst, lhs, rhs)
}

#[inline(always)]
pub const fn sub(dst: u8, lhs: u8, rhs: u8) -> Instruction {
    encode_abc(OP_SUB, dst, lhs, rhs)
}

#[inline(always)]
pub const fn load_int(dst: u8, value: i16) -> Instruction {
    encode_asbx(OP_LOAD_INT, dst, value)
}

#[inline(always)]
pub const fn mov(dst: u8, src: u8) -> Instruction {
    encode_abc(OP_MOV, dst, src, 0)
}

#[inline(always)]
pub const fn stop() -> Instruction {
    encode_ax(OP_STOP, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_abc() {
        let insn = add(1, 2, 3);
        assert_eq!(opcode(insn), OP_ADD);
        assert_eq!(field_a(insn), 1);
        assert_eq!(field_b(insn), 2);
        assert_eq!(field_c(insn), 3);
    }

    #[test]
    fn roundtrip_load_int_positive() {
        let insn = load_int(5, 1000);
        assert_eq!(opcode(insn), OP_LOAD_INT);
        assert_eq!(field_a(insn), 5);
        assert_eq!(field_sbx(insn), 1000);
    }

    #[test]
    fn roundtrip_load_int_negative() {
        let insn = load_int(0, -42);
        assert_eq!(opcode(insn), OP_LOAD_INT);
        assert_eq!(field_a(insn), 0);
        assert_eq!(field_sbx(insn), -42);
    }

    #[test]
    fn roundtrip_mov() {
        let insn = mov(7, 3);
        assert_eq!(opcode(insn), OP_MOV);
        assert_eq!(field_a(insn), 7);
        assert_eq!(field_b(insn), 3);
    }

    #[test]
    fn roundtrip_nop() {
        assert_eq!(opcode(nop()), OP_NOP);
    }

    #[test]
    fn roundtrip_stop() {
        assert_eq!(opcode(stop()), OP_STOP);
    }

    #[test]
    fn roundtrip_ax() {
        let insn = encode_ax(OP_NOP, 0x00AB_CDEF);
        assert_eq!(field_ax(insn), 0x00AB_CDEF);
    }

    #[test]
    fn roundtrip_sax_negative() {
        let insn = encode_sax(OP_NOP, -1);
        assert_eq!(field_sax(insn), -1);
    }

    #[test]
    fn roundtrip_sax_positive() {
        let insn = encode_sax(OP_NOP, 12345);
        assert_eq!(field_sax(insn), 12345);
    }

    #[test]
    fn roundtrip_sax_min() {
        let min = -(1i32 << 23);
        let insn = encode_sax(OP_NOP, min);
        assert_eq!(field_sax(insn), min);
    }
}
