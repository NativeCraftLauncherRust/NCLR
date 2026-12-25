//! NCLR packet-local run encoding. No shared dictionaries or connection history.
use crate::{Error, Result};

fn filter(data: &mut [u8], step: i8, reverse: bool) {
    let d = step.unsigned_abs() as usize;
    if d == 0 {
        return;
    }
    for i in d..data.len() {
        let at = if reverse { i } else { data.len() - 1 - (i - d) };
        let prev = data[at - d];
        data[at] = if step < 0 {
            data[at] ^ prev
        } else if reverse {
            data[at].wrapping_add(prev)
        } else {
            data[at].wrapping_sub(prev)
        };
    }
}

pub(crate) fn encode(body: &[u8], out: &mut Vec<u8>, min: u8, steps: [i8; 4]) {
    let start = out.len();
    let mut bytes = body.to_vec();
    for step in steps {
        filter(&mut bytes, step, false)
    }
    out.push(1);
    let mut pos = 0;
    let mut literal = 0;
    let flush = |out: &mut Vec<u8>, slice: &[u8]| {
        if !slice.is_empty() {
            out.push((slice.len() - 1) as u8);
            out.extend_from_slice(slice)
        }
    };
    while pos < bytes.len() {
        let mut end = pos + 1;
        while end < bytes.len() && end - pos < 128 && bytes[end] == bytes[pos] {
            end += 1
        }
        if end - pos >= min as usize {
            flush(out, &bytes[literal..pos]);
            out.push(128 | ((end - pos - 1) as u8));
            out.push(bytes[pos]);
            pos = end;
            literal = pos;
        } else {
            pos += 1;
            if pos - literal == 128 {
                flush(out, &bytes[literal..pos]);
                literal = pos
            }
        }
    }
    flush(out, &bytes[literal..]);
    if out.len() - start >= body.len() + 1 {
        out.truncate(start);
        out.push(0);
        out.extend_from_slice(body)
    }
}
pub(crate) fn decode(input: &[u8], size: usize, min: u8, steps: [i8; 4]) -> Result<Vec<u8>> {
    let bad = || Error::new("invalid NCLR run packet");
    let (&mode, mut src) = input.split_first().ok_or_else(bad)?;
    if mode == 0 && src.len() == size {
        return Ok(src.to_vec());
    }
    if mode != 1 || size > crate::frame::MAX_UNCOMPRESSED || size > src.len().saturating_mul(64) {
        return Err(bad());
    }
    let mut out = Vec::with_capacity(size.min(65536));
    while let Some((&tag, rest)) = src.split_first() {
        let len = usize::from(tag & 127) + 1;
        if len > size - out.len() {
            return Err(bad());
        }
        if tag & 128 != 0 {
            if len < min as usize {
                return Err(bad());
            }
            let (&v, tail) = rest.split_first().ok_or_else(bad)?;
            out.resize(out.len() + len, v);
            src = tail;
        } else {
            out.extend_from_slice(rest.get(..len).ok_or_else(bad)?);
            src = &rest[len..];
        }
    }
    if out.len() != size {
        return Err(bad());
    }
    for step in steps.into_iter().rev() {
        filter(&mut out, step, true)
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn boundaries() {
        for steps in [[0; 4], [1, -4, 0, 0], [-1, 2, -3, 4]] {
            for n in [1, 2, 3, 127, 128, 129, 256, 4096] {
                for b in [vec![42; n], (0..n).map(|i| i as u8).collect()] {
                    let mut out = vec![9];
                    encode(&b, &mut out, 3, steps);
                    assert_eq!(decode(&out[1..], n, 3, steps).unwrap(), b);
                    assert!(decode(&out[1..out.len() - 1], n, 3, steps).is_err());
                }
            }
        }
        for bad in [&[1, 255, 9][..], &[1, 2, 3], &[1, 128, 0], &[2, 0, 0, 0]] {
            assert!(decode(bad, 3, 3, [0; 4]).is_err())
        }
    }
}
