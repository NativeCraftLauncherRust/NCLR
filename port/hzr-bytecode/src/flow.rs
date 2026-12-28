//! Decode once on first use. All control transfers, including exception
//! handlers, are translated to instruction indices before the first step.
use super::classfile::{Code, Handler};
type Result<T> = std::result::Result<T, String>;

#[derive(Debug, Copy, Clone)]
pub struct Op {
    pub code: u8,
    pub arg: i32,
    pub extra: i16,
}

#[derive(Debug)]
pub struct Body {
    pub ops: Vec<Op>,
    pub cases: Vec<Vec<(i32, usize)>>,
    pub handlers: Vec<(usize, usize, usize, u16)>,
    pub locals: usize,
    pub stack: usize,
}

struct Input<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Input<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N]> {
        let data = self
            .bytes
            .get(self.at..self.at + N)
            .ok_or("truncated instruction")?;
        self.at += N;
        Ok(data.try_into().unwrap())
    }
    fn byte(&mut self) -> Result<u8> {
        Ok(self.take::<1>()?[0])
    }
    fn word(&mut self) -> Result<u16> {
        Ok(u16::from_be_bytes(self.take()?))
    }
    fn int(&mut self) -> Result<i32> {
        Ok(i32::from_be_bytes(self.take()?))
    }
}

pub fn decode(src: &Code, handlers: &[Handler]) -> Result<Body> {
    let mut input = Input {
        bytes: &src.bytes,
        at: 0,
    };
    let mut body = Body {
        ops: Vec::new(),
        cases: Vec::new(),
        handlers: Vec::new(),
        locals: src.max_locals.into(),
        stack: src.max_stack.into(),
    };
    if body.locals > 1024 || body.stack > 1024 || src.bytes.is_empty() || src.bytes.len() > 65535 {
        return Err("method frame or code too large".into());
    }
    let len = src.bytes.len();
    let mut offsets = vec![usize::MAX; len];
    let mut branches = Vec::new();
    while input.at < len {
        let pc = input.at;
        offsets[pc] = body.ops.len();
        let target = |n: i32| -> Result<i32> {
            let dest = (pc as i32).checked_add(n).ok_or("branch overflow")?;
            if dest < 0 || dest as usize >= len {
                return Err("branch outside method".into());
            }
            Ok(dest)
        };
        let mut code = input.byte()?;
        let mut extra = 0;
        let arg = match code {
            0x10 => input.byte()? as i8 as i32,
            0x11 => input.word()? as i16 as i32,
            0x12 | 0x15..=0x19 | 0x36..=0x3a | 0xbc => input.byte()? as i32,
            0x13 | 0x14 | 0xb2..=0xb8 | 0xbb | 0xbd | 0xc0 | 0xc1 => input.word()? as i32,
            0x1a..=0x2d | 0x3b..=0x4e => {
                let (base, generic) = if code < 0x3b {
                    (0x1a, 0x15)
                } else {
                    (0x3b, 0x36)
                };
                let slot = code - base;
                code = generic + slot / 4;
                (slot % 4) as i32
            }
            0x84 => {
                let index = input.byte()?;
                extra = i16::from(input.byte()? as i8);
                i32::from(index)
            }
            0x99..=0xa8 | 0xc6..=0xc9 => {
                branches.push(body.ops.len());
                let rel = if code == 0xc8 || code == 0xc9 {
                    input.int()?
                } else {
                    input.word()? as i16 as i32
                };
                target(rel)?
            }
            0xa9 => input.byte()? as i32,
            0xaa | 0xab => {
                while input.at % 4 != 0 {
                    input.byte()?;
                }
                branches.push(body.ops.len());
                let default = target(input.int()?)?;
                let (low, count) = if code == 0xaa {
                    let low = input.int()?;
                    let high = input.int()?;
                    let n = i64::from(high) - i64::from(low) + 1;
                    if !(1..=16384).contains(&n) {
                        return Err("tableswitch range".into());
                    }
                    (low, n as i32)
                } else {
                    (0, input.int()?)
                };
                if !(0..=16384).contains(&count) {
                    return Err("lookupswitch range".into());
                }
                let mut cases: Vec<(i32, usize)> = Vec::new();
                for i in 0..count {
                    let key = if code == 0xaa { low + i } else { input.int()? };
                    if cases.last().is_some_and(|(prev, _)| *prev >= key) {
                        return Err("unsorted switch".into());
                    }
                    cases.push((key, target(input.int()?)? as usize));
                }
                extra = body.cases.len() as i16;
                body.cases.push(cases);
                default
            }
            0xb9 | 0xba => {
                let index = input.word()?;
                extra = i16::from(input.byte()?);
                if (code == 0xb9) != (extra > 0) || input.byte()? != 0 {
                    return Err("malformed invocation".into());
                }
                index.into()
            }
            0xc4 => {
                code = input.byte()?;
                let index = input.word()?;
                match code {
                    0x84 => extra = input.word()? as i16,
                    0x15..=0x19 | 0x36..=0x3a => (),
                    _ => return Err("invalid wide opcode".into()),
                }
                index.into()
            }
            0xc5 => {
                let index = input.word()?;
                extra = i16::from(input.byte()?);
                if !(1..=8).contains(&extra) {
                    return Err("array rank".into());
                }
                index.into()
            }
            0x00..=0x0f
            | 0x2e..=0x35
            | 0x4f..=0x83
            | 0x85..=0x98
            | 0xac..=0xb1
            | 0xbe
            | 0xbf
            | 0xc2
            | 0xc3 => 0,
            _ => return Err(format!("unsupported opcode {code:#x}")),
        };
        if matches!(code,0x15..=0x19|0x36..=0x3a|0x84|0xa9) && arg as usize >= body.locals {
            return Err("invalid local slot".into());
        }
        body.ops.push(Op { code, arg, extra });
    }
    let lookup = |pc: usize| {
        offsets
            .get(pc)
            .copied()
            .filter(|i| *i != usize::MAX)
            .ok_or("not an instruction boundary")
    };
    for i in branches {
        body.ops[i].arg = lookup(body.ops[i].arg as usize)? as i32;
    }
    for (_, dest) in body.cases.iter_mut().flatten() {
        *dest = lookup(*dest)?;
    }
    for h in handlers {
        if h.end <= h.start {
            return Err("invalid exception range".into());
        }
        body.handlers.push((
            lookup(h.start as usize)?,
            if h.end as usize == len {
                body.ops.len()
            } else {
                lookup(h.end as usize)?
            },
            lookup(h.target as usize)?,
            h.catch,
        ));
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_partial_and_misaligned_branches() {
        let code = |v: &[u8]| Code {
            bytes: v.to_vec(),
            max_stack: 2,
            max_locals: 1,
        };
        for bytes in [
            &[0x11, 1][..],
            &[0xa7, 0, 1, 0xb1],
            &[0xc8, 127, 255, 255, 255],
            &[0x84, 2, 1],
            &[0xaa],
            &[0xc4, 0x84, 0],
        ] {
            assert!(decode(&code(bytes), &[]).is_err());
        }
        assert_eq!(
            decode(&code(&[0x03, 0x99, 0, 4, 0x00, 0xb1]), &[])
                .unwrap()
                .ops[1]
                .arg,
            3
        );
        let jsr = decode(&code(&[0xa8, 0, 3, 0xb1]), &[]).unwrap();
        assert_eq!(jsr.ops[0].code, 0xa8);
        assert_eq!(jsr.ops[0].arg, 1);
        let ret = decode(&code(&[0xa9, 0]), &[]).unwrap();
        assert_eq!(ret.ops[0].code, 0xa9);
        assert_eq!(ret.ops[0].arg, 0);
        let jsr_w = decode(&code(&[0xc9, 0, 0, 0, 5, 0xb1]), &[]).unwrap();
        assert_eq!(jsr_w.ops[0].code, 0xc9);
        assert_eq!(jsr_w.ops[0].arg, 1);
    }
}
